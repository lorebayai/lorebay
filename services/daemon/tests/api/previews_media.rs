use std::ops::Range;

use futures_util::future::join_all;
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
use crate::previews::{preview, ready_state, rendition_state, store_inline};
use crate::previews_renderer::{Call, Renderer, STILL, pack, refusal, rendered};
use crate::previews_route::{assert_safety_headers, get_rendition};
use crate::tasks::helpers::SPACE;

#[tokio::test]
async fn read_preview_media_serves_source_ranges() {
    let (mut renderer, server) = start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let media = media_bytes();
    let clip = store_inline(&server, &agent, &task, "clip.mp4", &media).await;
    let held = held_playable(&mut renderer, None).await;
    // The poster's facts already say the source plays.
    let body = ready_state(&server, &browser, clip["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    assert_eq!(body["renditions"][2]["state"], "preparing");
    let token = grant(&server, &browser, &body, "media").await;
    let early = read_media(&server, Method::GET, &token, None).await;
    assert_problem(early, StatusCode::NOT_FOUND, "not_found.generic").await;
    answer(held, None);
    assert_plays(&server, &browser, &clip, ("video/mp4", &media, 0)).await;
    server.stop().await;
}

#[tokio::test]
async fn read_preview_media_serves_each_playing_format_from_its_bytes() {
    let (mut renderer, server) = start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let media = media_bytes();
    let others = [
        ("clip.webm", "video/webm"),
        ("sound.mp3", "audio/mpeg"),
        ("sound.M4A", "audio/mp4"),
        ("sound.wav", "audio/wav"),
    ];
    let mut files = Vec::new();
    for (name, _) in others {
        files.push(store_inline(&server, &agent, &task, name, &media).await);
    }
    // The video's three calls and one for each audio file.
    for _ in 0..6 {
        answer(renderer.call().await, None);
    }
    let checks = files.iter().zip(others).map(|(file, (_, media_type))| {
        assert_plays(&server, &browser, file, (media_type, &media, 0))
    });
    join_all(checks).await;
    server.stop().await;
}

#[tokio::test]
async fn read_preview_media_serves_playable_ranges() {
    let (mut renderer, server) = start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let media = media_bytes();
    let film = store_inline(&server, &agent, &task, "film.mkv", b"mkv").await;
    let sound = store_inline(&server, &agent, &task, "sound.flac", b"flac").await;
    let copy = Some(("video/mp4", media.as_slice()));
    let mut held = None;
    // The video's three calls and the audio file's one run at once.
    for _ in 0..4 {
        let call = renderer.call().await;
        if call.request["file_kind"] == "audio" {
            answer(call, Some(("audio/mp4", &media)));
        } else if call.request["rendition_kind"] == "playable" {
            held = Some(call);
        } else {
            answer(call, copy);
        }
    }
    let body = ready_state(&server, &browser, film["id"].as_str().unwrap()).await;
    assert_eq!(body["state"], "ready");
    assert_eq!(body["renditions"][2]["state"], "preparing");
    answer(held.unwrap(), copy);
    assert_plays(&server, &browser, &film, ("video/mp4", &media, 1)).await;
    assert_plays(&server, &browser, &sound, ("audio/mp4", &media, 1)).await;
    server.stop().await;
}

#[tokio::test]
async fn read_preview_media_refuses_after_access_or_version_ends() {
    let (mut renderer, server) = start().await;
    let (person, agent, task) = prepare(&server).await;
    let clip = store_inline(&server, &agent, &task, "clip.mp4", b"video").await;
    for _ in 0..3 {
        answer(renderer.call().await, None);
    }
    add_viewer(&server, &person, "bob").await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let id = clip["id"].as_str().unwrap();
    rendition_state(&server, &bob, id, ("still", "ready")).await;
    let body = rendition_state(&server, &bob, id, ("playable", "ready")).await;
    let media = grant(&server, &bob, &body, "media").await;
    let picture = grant(&server, &bob, &body, "rendition").await;
    assert_media_plays(&server, &media).await;
    let renewed = renew_ok(&server, &bob, &[&media]).await;
    assert!(renewed["items"][0]["expires_at"].is_string());
    let still = get_rendition(&server, &media, "still/240").await;
    assert_problem(still, StatusCode::NOT_FOUND, "not_found.generic").await;
    let played = read_media(&server, Method::GET, &picture, None).await;
    assert_problem(played, StatusCode::NOT_FOUND, "not_found.generic").await;
    let member = format!("{}/members/bob", namespace_space_path(SPACE));
    let confirm = json!({"confirm": true});
    let removed = request(&server, &person, Method::DELETE, &member, confirm).await;
    assert_eq!(removed.status(), StatusCode::OK);
    assert_media_ended(&server, &bob, &media).await;
    add_viewer(&server, &person, "bob").await;
    assert_media_plays(&server, &media).await;
    erase_version(&server, body["version_id"].as_str().unwrap()).await;
    assert_media_ended(&server, &bob, &media).await;
    server.stop().await;
}

#[tokio::test]
async fn issue_preview_grants_refuses_media_when_rich_previews_is_off() {
    let renderer = Renderer::start().await;
    let server = Server::configured(|settings| {
        renderer.configure(settings);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let clip = store_inline(&server, &agent, &task, "clip.mp4", b"video").await;
    let response = preview(&server, &browser, clip["id"].as_str().unwrap(), "1").await;
    let body: Value = response.json().await.unwrap();
    let version = body["version_id"].as_str().unwrap();
    let items = [(version, "rendition"), (version, "media")];
    let issued = issue_ok(&server, &browser, &items).await;
    assert!(issued["items"][0]["grant"].is_object(), "{issued}");
    assert_refused_item(&issued["items"][1], "previews.purpose_not_offered");
    server.stop().await;
}

#[tokio::test]
async fn video_stays_ready_when_playable_fails() {
    let (mut renderer, server) = start().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let film = store_inline(&server, &agent, &task, "broken.mkv", b"mkv").await;
    let unrenderable = || {
        refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "render.unrenderable",
            None,
        )
    };
    let held = held_playable(&mut renderer, Some(("video/mp4", b"copy"))).await;
    held.answer(unrenderable());
    for _ in 0..2 {
        renderer.call().await.answer(unrenderable());
    }
    let id = film["id"].as_str().unwrap();
    ready_state(&server, &browser, id).await;
    let body = rendition_state(&server, &browser, id, ("playable", "failed")).await;
    assert_eq!(
        [&body["state"], &body["reason"], &body["detail"]],
        [&json!("ready"), &Value::Null, &Value::Null]
    );
    assert_eq!(
        body["renditions"],
        json!([
            {"kind":"still","state":"ready","reason":null,"parts":3},
            {"kind":"sprite","state":"ready","reason":null,"parts":1},
            {"kind":"playable","state":"failed","reason":"failed","parts":0},
        ])
    );
    let media = grant(&server, &browser, &body, "media").await;
    let response = read_media(&server, Method::GET, &media, None).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let picture = grant(&server, &browser, &body, "rendition").await;
    let response = get_rendition(&server, &picture, "still/240").await;
    assert_eq!(response.status(), StatusCode::OK);
    server.stop().await;
}

/// A `lorebayd` that renders with the double and releases both preview surfaces.
async fn start() -> (Renderer, Server) {
    let renderer = Renderer::start().await;
    let server = Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            renderer.configure(settings);
            settings["release"]["rich_previews"] = json!(true);
            settings["previews"]["grant_key"] = json!(KEY_1);
        },
    )
    .await;
    (renderer, server)
}

/// Longer than one 64 KiB frame, with bytes that differ by position.
fn media_bytes() -> Vec<u8> {
    (0..70_000_u32).map(|i| (i % 251) as u8).collect()
}

/// Answers a media call as the sidecar does: `copy` is its `playable`, and `None` a source that plays.
fn answer(call: Call, copy: Option<(&str, &[u8])>) {
    let bytes = match call.request["rendition_kind"].as_str().unwrap() {
        "still" => pack("image/png", STILL),
        "sprite" => pack("image/png", &[("sprite", b"sheet")]),
        _ => copy.map_or_else(Vec::new, |(media_type, bytes)| {
            pack(media_type, &[("playable", bytes)])
        }),
    };
    let facts = json!({"plays_from_source": copy.is_none()});
    call.answer(rendered(bytes, facts));
}

/// Answers a video's `still` and `sprite` calls, and keeps its `playable` one.
async fn held_playable(renderer: &mut Renderer, copy: Option<(&str, &[u8])>) -> Call {
    let mut held = None;
    for _ in 0..3 {
        let call = renderer.call().await;
        if call.request["rendition_kind"] == "playable" {
            held = Some(call);
        } else {
            answer(call, copy);
        }
    }
    held.unwrap()
}

async fn grant(server: &Server, browser: &Value, preview: &Value, purpose: &str) -> String {
    let version = preview["version_id"].as_str().unwrap();
    let issued = issue_ok(server, browser, &[(version, purpose)]).await;
    let token = &issued["items"][0]["grant"]["token"];
    token.as_str().unwrap().to_owned()
}

async fn read_media(server: &Server, method: Method, token: &str, range: Option<&str>) -> Response {
    let url = format!("{}/previews/{token}/media", server.public_url);
    let mut request = server.client.request(method, url);
    if let Some(range) = range {
        request = request.header("range", range);
    }
    request.send().await.unwrap()
}

/// Waits for the version and its `playable`, of `parts` parts, then checks what a player of it gets.
async fn assert_plays(
    server: &Server,
    browser: &Value,
    file: &Value,
    (media_type, media, parts): (&str, &[u8], u32),
) {
    let id = file["id"].as_str().unwrap();
    ready_state(server, browser, id).await;
    let body = rendition_state(server, browser, id, ("playable", "ready")).await;
    assert_eq!(body["state"], "ready");
    let renditions = body["renditions"].as_array().unwrap();
    assert_eq!(renditions.last().unwrap()["parts"], parts);
    let token = grant(server, browser, &body, "media").await;
    assert_partial_answers(server, &token, (media_type, media)).await;
    assert_whole_answers(server, &token, (media_type, media)).await;
}

async fn assert_partial_answers(server: &Server, token: &str, (media_type, media): (&str, &[u8])) {
    let length = media.len();
    let asked: [(&str, Range<usize>); 5] = [
        ("bytes=0-1", 0..2),
        ("bytes=65530-65545", 65_530..65_546),
        ("bytes=69000-", 69_000..length),
        ("bytes=-100", length - 100..length),
        ("bytes=69990-80000", 69_990..length),
    ];
    for (range, sent) in asked {
        let response = read_media(server, Method::GET, token, Some(range)).await;
        let status = StatusCode::PARTIAL_CONTENT;
        let content_range = format!("bytes {}-{}/{length}", sent.start, sent.end - 1);
        let expected = (status, media_type, sent.len());
        let body = media_body(response, expected, Some(&content_range)).await;
        assert!(body == media[sent], "{media_type} {range}");
    }
}

async fn assert_whole_answers(server: &Server, token: &str, (media_type, media): (&str, &[u8])) {
    // A converted copy's pack still has bytes here, so a range resolved against it would answer 206.
    let past = format!("bytes={}-", media.len());
    for (method, range, sent) in [
        (Method::GET, None, media),
        (Method::GET, Some(past.as_str()), media),
        (Method::HEAD, None, &[][..]),
    ] {
        let response = read_media(server, method, token, range).await;
        let expected = (StatusCode::OK, media_type, media.len());
        let body = media_body(response, expected, None).await;
        assert!(body == sent, "{media_type} {range:?}");
    }
}

/// Checks an answer's status and headers, and gives its body.
async fn media_body(
    response: Response,
    (status, media_type, length): (StatusCode, &str, usize),
    content_range: Option<&str>,
) -> Vec<u8> {
    assert_eq!(response.status(), status, "{media_type}");
    let headers = response.headers();
    assert_safety_headers(headers);
    assert_eq!(headers["content-type"], media_type);
    assert_eq!(headers["content-length"], length.to_string());
    assert_eq!(headers["accept-ranges"], "bytes");
    let sent = headers.get("content-range");
    assert_eq!(sent.map(|value| value.to_str().unwrap()), content_range);
    response.bytes().await.unwrap().to_vec()
}

async fn assert_media_plays(server: &Server, token: &str) {
    let response = read_media(server, Method::GET, token, Some("bytes=0-1")).await;
    assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
}

async fn assert_media_ended(server: &Server, caller: &Value, token: &str) {
    let response = read_media(server, Method::GET, token, Some("bytes=0-1")).await;
    assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    let renewed = renew_ok(server, caller, &[token]).await;
    assert_refused_item(&renewed["items"][0], "previews.grant_refused");
}
