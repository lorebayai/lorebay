use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{TimeDelta, Utc};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
};
use reqwest::{Method, Response, StatusCode};
use sea_orm::{SqliteTransactionMode, TransactionOptions, TransactionTrait};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::agents::agent_files::helpers::{prepare, registration};
use crate::agents::agent_files::records::erase_version;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_for, create_password_session_ok, create_space, decode_claims,
    join_agent_in_space, namespace_space_path, request,
};
use crate::previews::{inline, large_image, preview, ready_state, store_inline};
use crate::previews_route::{get_rendition, ready_grant};
use crate::tasks::helpers::{SPACE, create};

const DEVICE_B: &str = "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA";
pub(crate) const KEY_1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const KEY_2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const KEY_3: &str = "3333333333333333333333333333333333333333333333333333333333333333";

pub(crate) async fn post_grants(
    server: &Server,
    caller: &Value,
    namespace: &str,
    suffix: &str,
    body: Value,
) -> Response {
    server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/preview-grants{suffix}"),
            "127.0.0.1",
        )
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}

pub(crate) async fn issue_ok(server: &Server, caller: &Value, items: &[(&str, &str)]) -> Value {
    let payload: Vec<_> = items
        .iter()
        .map(|(version_id, purpose)| json!({"version_id": version_id, "purpose": purpose}))
        .collect();
    // SQLite has one writer: a grant write that waits past its bound is answered for a retry.
    timeout(TEST_TIMEOUT, async {
        loop {
            let response = post_grants(server, caller, "team", "", json!({"items": payload})).await;
            let status = response.status();
            let body: Value = response.json().await.unwrap();
            if body["code"] != "server.timeout" {
                assert_eq!(status, StatusCode::OK, "{body}");
                return body;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap()
}

pub(crate) async fn renew_ok(server: &Server, caller: &Value, tokens: &[&str]) -> Value {
    let response = post_grants(
        server,
        caller,
        "team",
        "/renewals",
        json!({"tokens": tokens}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

#[tokio::test]
async fn issue_preview_grants_grants_renditions_and_refuses_other_purposes() {
    let server = Server::configured(|settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let (previews, big_preview) = seed_t1_previews(&server, &agent, &task, &browser).await;
    let v: Vec<_> = previews
        .iter()
        .map(|p| p["version_id"].as_str().unwrap())
        .collect();
    let unknown = Uuid::now_v7().to_string();
    let payload: Vec<_> = [
        (v[0], "rendition"),
        (v[1], "rendition"),
        (big_preview["version_id"].as_str().unwrap(), "rendition"),
        (v[2], "rendition"),
        (v[3], "rendition"),
        (v[1], "media"),
        (v[1], "frame"),
        (&unknown, "rendition"),
        ("abc", "rendition"),
    ]
    .into_iter()
    .map(|(version_id, purpose)| json!({"version_id": version_id, "purpose": purpose}))
    .collect();
    let response = post_grants(&server, &browser, "team", "", json!({"items": payload})).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert!(!response.headers().contains_key("etag"));
    let body: Value = response.json().await.unwrap();
    let list = body["items"].as_array().unwrap();
    assert_eq!(list.len(), 9);
    for (item, expected) in list[..3]
        .iter()
        .zip([&previews[0], &previews[1], &big_preview])
    {
        assert_issued_grant(item, &server.public_url, expected);
    }
    assert_eq!(list[1]["grant"]["preview"]["state"], "ready");
    assert_eq!(list[2]["grant"]["preview"]["state"], "failed");
    assert_eq!(list[2]["grant"]["preview"]["reason"], "over_limit");
    // The Markdown file's renditions hold no display.
    let token = list[0]["grant"]["token"].as_str().unwrap();
    let display = get_rendition(&server, token, "display").await;
    assert_problem(display, StatusCode::NOT_FOUND, "not_found.generic").await;
    for item in &list[3..7] {
        assert_refused_item(item, "previews.purpose_not_offered");
    }
    for item in &list[7..9] {
        assert_refused_item(item, "not_found.generic");
    }
    let tab = issue_ok(&server, &browser, &[(v[1], "tab")]).await;
    assert_refused_item(&tab["items"][0], "previews.purpose_not_offered");
    server.stop().await;
}

#[tokio::test]
async fn issue_preview_grants_addresses_the_preview_base() {
    let server = Server::configured(|settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
        settings["bases"]["previews"] = json!("https://lorebay.test/previews/edge");
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let photo = inline(&server, &agent, &task, "photo.png").await;
    let version = ready_state(&server, &browser, photo["id"].as_str().unwrap()).await;
    let body = issue_ok(
        &server,
        &browser,
        &[(version["version_id"].as_str().unwrap(), "rendition")],
    )
    .await;
    let grant = &body["items"][0]["grant"];
    let token = grant["token"].as_str().unwrap();
    assert_eq!(
        grant["address"],
        format!("https://lorebay.test/previews/edge/previews/{token}/")
    );
    let url = format!(
        "{}/previews/edge/previews/{token}/still/240",
        server.public_url
    );
    let request = server.client.get(url).header("host", "lorebay.test");
    let response = request.send().await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let policies = response.headers().get_all("content-security-policy");
    assert_eq!(
        policies.iter().collect::<Vec<_>>(),
        ["sandbox; default-src 'none'"]
    );
    server.stop().await;
}

#[tokio::test]
async fn issue_and_renew_refuse_invalid_bodies() {
    let server = Server::configured(|settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let id = Uuid::now_v7().to_string();
    let many_items: Vec<_> = (0..101)
        .map(|_| json!({"version_id": id, "purpose": "rendition"}))
        .collect();
    let many_tokens: Vec<_> = (0..101).map(|_| "tok").collect();
    for (suffix, body) in [
        ("", json!({"items": []})),
        ("", json!({"items": many_items})),
        (
            "",
            json!({"items": [{"version_id": id, "purpose": "poster"}]}),
        ),
        (
            "",
            json!({"items": [{"version_id": id, "purpose": "tab"}, {"version_id": id, "purpose": "rendition"}]}),
        ),
        (
            "",
            json!({"items": [{"version_id": id, "purpose": "rendition", "client_hints": {"ua": "x"}}]}),
        ),
        (
            "",
            json!({"items": [{"version_id": id, "purpose": "frame"}], "client_hints": {"extra": "x"}}),
        ),
        ("/renewals", json!({"tokens": []})),
        ("/renewals", json!({"tokens": many_tokens})),
    ] {
        let response = post_grants(&server, &browser, "team", suffix, body).await;
        assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_refuse_other_callers_and_namespaces() {
    let server = start_with_bob().await;
    let (person, agent, _) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    for caller in [&person, &agent] {
        for suffix in ["", "/renewals"] {
            assert_problem(
                post_grants(&server, caller, "team", suffix, json!({})).await,
                StatusCode::FORBIDDEN,
                "caller.browser_only",
            )
            .await;
        }
    }
    for (suffix, body) in [
        (
            "",
            json!({"items": [{"version_id": Uuid::now_v7(), "purpose": "rendition"}]}),
        ),
        ("/renewals", json!({"tokens": ["bad"]})),
    ] {
        assert_problem(
            post_grants(&server, &browser, "bob", suffix, body).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_refuse_per_item_in_a_mixed_batch() {
    let server = start_with_bob().await;
    let (person, agent, team_task) = prepare(&server).await;
    let private = create_space(&server, &person, "Private").await;
    let private_slug = private["slug"].as_str().unwrap();
    join_agent_in_space(&server, &person, &agent, private_slug, "Upload agent").await;
    let private_task = create(&server, &agent, private_slug, "Secret").await;
    let team_file = inline(&server, &agent, &team_task, "team.md").await;
    let secret_body = json!({"name": "secret.md", "size": 2, "description": "Preview source", "content": "b2s=", "encoding": "base64"});
    let secret_task_id = private_task["task_id"].as_str().unwrap();
    let secret_res = registration(&server, &agent, private_slug, secret_task_id, secret_body).await;
    assert_eq!(secret_res.status(), StatusCode::CREATED);
    let secret_file: Value = secret_res.json().await.unwrap();
    add_viewer(&server, &person, "bob").await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let team_p = preview_json(&server, &alice, team_file["id"].as_str().unwrap()).await;
    let team_v = team_p["version_id"].as_str().unwrap();
    let secret_id = secret_file["id"].as_str().unwrap();
    let secret_p = preview_in(&server, &alice, private_slug, secret_id).await;
    let secret_v = secret_p["version_id"].as_str().unwrap();
    let alice_issued = issue_ok(&server, &alice, &[(secret_v, "rendition")]).await;
    let alice_token = alice_issued["items"][0]["grant"]["token"].as_str().unwrap();
    let bob_issue = issue_ok(
        &server,
        &bob,
        &[
            (team_v, "rendition"),
            (secret_v, "rendition"),
            (secret_v, "media"),
            (secret_v, "frame"),
        ],
    )
    .await;
    let bob_token = bob_issue["items"][0]["grant"]["token"].as_str().unwrap();
    assert_refused_item(&bob_issue["items"][1], "not_found.generic");
    assert_refused_item(&bob_issue["items"][2], "not_found.generic");
    assert_refused_item(&bob_issue["items"][3], "not_found.generic");
    let bob_renew = renew_ok(&server, &bob, &[bob_token, alice_token]).await;
    assert!(bob_renew["items"][0]["expires_at"].is_string());
    assert_refused_item(&bob_renew["items"][1], "previews.grant_refused");
    let own_ns: Value = post_grants(
        &server,
        &bob,
        "bob",
        "",
        json!({"items": [
            {"version_id": team_v, "purpose": "rendition"},
            {"version_id": team_v, "purpose": "media"},
            {"version_id": team_v, "purpose": "frame"},
        ]}),
    )
    .await
    .json()
    .await
    .unwrap();
    for item in own_ns["items"].as_array().unwrap() {
        assert_refused_item(item, "not_found.generic");
    }
    server.stop().await;
}

#[tokio::test]
async fn renew_preview_grants_renews_own_session_only() {
    let server = Server::configured(|settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let session_a = create_password_session_ok(&server, DEVICE_A).await;
    let session_b = create_password_session_ok(&server, DEVICE_B).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    let v_id = preview_json(&server, &session_a, notes["id"].as_str().unwrap()).await;
    let issued = issue_ok(
        &server,
        &session_a,
        &[(v_id["version_id"].as_str().unwrap(), "rendition")],
    )
    .await;
    let token = issued["items"][0]["grant"]["token"].as_str().unwrap();
    let own_body = json!({"tokens": [token]});
    let own_res = post_grants(&server, &session_a, "team", "/renewals", own_body).await;
    assert_eq!(own_res.status(), StatusCode::OK);
    assert_eq!(own_res.headers()["cache-control"], "private, no-store");
    assert!(!own_res.headers().contains_key("etag"));
    let own: Value = own_res.json().await.unwrap();
    assert!(own["items"][0]["expires_at"].is_string());
    let other = renew_ok(&server, &session_b, &[token]).await;
    assert_refused_item(&other["items"][0], "previews.grant_refused");
    let mut raw = URL_SAFE_NO_PAD.decode(token).unwrap();
    let id_only = URL_SAFE_NO_PAD.encode(&raw[..16]);
    raw[16] ^= 1;
    let tampered = URL_SAFE_NO_PAD.encode(&raw);
    let mixed = renew_ok(&server, &session_a, &[&tampered, &id_only, "bad", token]).await;
    for slot in &mixed["items"].as_array().unwrap()[..3] {
        assert_refused_item(slot, "previews.grant_refused");
    }
    assert!(mixed["items"][3]["expires_at"].is_string());
    let dup = renew_ok(&server, &session_a, &[token, token]).await;
    assert_eq!(dup["items"][0]["expires_at"], dup["items"][1]["expires_at"]);
    let sign_out = server
        .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
        .bearer_auth(session_b["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(sign_out.status(), StatusCode::OK);
    for (suffix, body) in [
        (
            "",
            json!({"items": [{"version_id": Uuid::now_v7(), "purpose": "rendition"}]}),
        ),
        ("/renewals", json!({"tokens": ["bad"]})),
    ] {
        let response = post_grants(&server, &session_b, "team", suffix, body).await;
        assert_problem(response, StatusCode::UNAUTHORIZED, "session.ended").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_refuse_after_access_or_version_ends() {
    let server = start_with_bob().await;
    let (person, agent, task) = prepare(&server).await;
    let image = include_bytes!("../fixtures/photo.png");
    let a = store_inline(&server, &agent, &task, "a.png", image).await;
    let b = store_inline(&server, &agent, &task, "b.png", image).await;
    add_viewer(&server, &person, "bob").await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let pa = ready_state(&server, &bob, a["id"].as_str().unwrap()).await;
    let pb = ready_state(&server, &bob, b["id"].as_str().unwrap()).await;
    let (va, vb) = (
        pa["version_id"].as_str().unwrap(),
        pb["version_id"].as_str().unwrap(),
    );
    let issued = issue_ok(&server, &bob, &[(va, "rendition"), (vb, "rendition")]).await;
    let ta = issued["items"][0]["grant"]["token"].as_str().unwrap();
    let tb = issued["items"][1]["grant"]["token"].as_str().unwrap();
    for token in [ta, tb] {
        let response = get_rendition(&server, token, "still/240").await;
        assert_eq!(response.status(), StatusCode::OK);
    }
    let removed = request(
        &server,
        &person,
        Method::DELETE,
        &format!("{}/members/bob", namespace_space_path(SPACE)),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    for token in [ta, tb] {
        let response = get_rendition(&server, token, "still/240").await;
        assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    }
    let removed_renew = renew_ok(&server, &bob, &[ta, tb]).await;
    assert_refused_item(&removed_renew["items"][0], "previews.grant_refused");
    assert_refused_item(&removed_renew["items"][1], "previews.grant_refused");
    let removed_issue = issue_ok(&server, &bob, &[(va, "rendition"), (vb, "rendition")]).await;
    assert_refused_item(&removed_issue["items"][0], "not_found.generic");
    assert_refused_item(&removed_issue["items"][1], "not_found.generic");
    add_viewer(&server, &person, "bob").await;
    erase_version(&server, va).await;
    let erased = get_rendition(&server, ta, "still/240").await;
    assert_problem(erased, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    let kept = get_rendition(&server, tb, "still/240").await;
    assert_eq!(kept.status(), StatusCode::OK);
    let erased_issue = issue_ok(&server, &bob, &[(va, "rendition"), (vb, "rendition")]).await;
    assert_refused_item(&erased_issue["items"][0], "not_found.generic");
    assert!(erased_issue["items"][1]["grant"].is_object());
    let erased_renew = renew_ok(&server, &bob, &[ta, tb]).await;
    assert_refused_item(&erased_renew["items"][0], "previews.grant_refused");
    assert!(erased_renew["items"][1]["expires_at"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_answer_internal_without_a_grant_key() {
    let server = Server::start().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    for (suffix, body) in [
        (
            "",
            json!({"items": [{"version_id": Uuid::now_v7(), "purpose": "rendition"}]}),
        ),
        ("/renewals", json!({"tokens": ["bad"]})),
    ] {
        assert_problem(
            post_grants(&server, &browser, "team", suffix, body).await,
            StatusCode::INTERNAL_SERVER_ERROR,
            "server.internal",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn renewal_revives_a_lapsed_grant_across_one_rotation() {
    let server = Server::configured(|settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let photo = inline(&server, &agent, &task, "photo.png").await;
    let token = &ready_grant(&server, &browser, &photo).await;
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            token_id(token),
            (Utc::now() - TimeDelta::minutes(10)).fixed_offset(),
        )
        .await;
    let lapsed = get_rendition(&server, token, "still/240").await;
    assert_problem(lapsed, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    let revived = renew_ok(&server, &browser, &[token]).await;
    assert!(revived["items"][0]["expires_at"].is_string());
    let served = get_rendition(&server, token, "still/240").await;
    assert_eq!(served.status(), StatusCode::OK);
    let dir = server.stop().await;
    let server = Server::restart_configured(dir, |settings| {
        settings["previews"]["grant_key"] = json!(KEY_2);
        settings["previews"]["grant_key_previous"] = json!(KEY_1);
    })
    .await;
    let rotated = renew_ok(&server, &browser, &[token]).await;
    assert!(rotated["items"][0]["expires_at"].is_string());
    let served = get_rendition(&server, token, "still/240").await;
    assert_eq!(served.status(), StatusCode::OK);
    let dir = server.stop().await;
    let server = Server::restart_configured(dir, |settings| {
        settings["previews"]["grant_key"] = json!(KEY_3);
        settings["previews"]["grant_key_previous"] = json!(KEY_2);
    })
    .await;
    let retired = renew_ok(&server, &browser, &[token]).await;
    assert_refused_item(&retired["items"][0], "previews.grant_refused");
    let refused = get_rendition(&server, token, "still/240").await;
    assert_problem(refused, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    server.stop().await;
}

#[tokio::test]
async fn account_deletion_purges_its_grants() {
    let server = start_with_bob().await;
    let (person, agent, task) = prepare(&server).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    add_viewer(&server, &person, "bob").await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let preview_v = preview_json(&server, &alice, notes["id"].as_str().unwrap()).await;
    let version = preview_v["version_id"].as_str().unwrap();
    let alice_tok = issue_ok(&server, &alice, &[(version, "rendition")]).await["items"][0]["grant"]
        ["token"]
        .as_str()
        .unwrap()
        .to_owned();
    let bob_tok =
        issue_ok(&server, &bob, &[(version, "rendition")]).await["items"][0]["grant"]["token"]
            .as_str()
            .unwrap()
            .to_owned();
    assert!(renew_ok(&server, &alice, &[&alice_tok]).await["items"][0]["expires_at"].is_string());
    assert!(renew_ok(&server, &bob, &[&bob_tok]).await["items"][0]["expires_at"].is_string());
    let account_id = decode_claims(alice["access_token"].as_str().unwrap())["sub"]
        .as_str()
        .unwrap()
        .to_owned();
    erase_account(&server, &account_id).await;
    let refused = get_rendition(&server, &alice_tok, "still/240").await;
    assert_problem(refused, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    let reissued = issue_ok(&server, &alice, &[(version, "rendition")]).await;
    assert_refused_item(&reissued["items"][0], "not_found.generic");
    timeout(TEST_TIMEOUT, async {
        loop {
            let res = renew_ok(&server, &alice, &[&alice_tok]).await;
            if res["items"][0]["refusal"]["code"] == "previews.grant_refused" {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    let bob_after = renew_ok(&server, &bob, &[&bob_tok]).await;
    assert!(bob_after["items"][0]["expires_at"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn retention_deletes_grants_a_day_after_they_lapse() {
    let server = Server::configured(|settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    let version = preview_json(&server, &browser, notes["id"].as_str().unwrap()).await;
    let v_id = version["version_id"].as_str().unwrap();
    let issued = issue_ok(
        &server,
        &browser,
        &[(v_id, "rendition"), (v_id, "rendition")],
    )
    .await;
    let t1 = issued["items"][0]["grant"]["token"].as_str().unwrap();
    let t2 = issued["items"][1]["grant"]["token"].as_str().unwrap();
    let now = Utc::now();
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            token_id(t1),
            (now - TimeDelta::hours(25)).fixed_offset(),
        )
        .await;
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            token_id(t2),
            (now - TimeDelta::hours(23)).fixed_offset(),
        )
        .await;
    let dir = server.stop().await;
    let mut server = Server::restart_configured(dir, |settings| {
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    server
        .wait_for_worker_event("preview grant retention sweep finished")
        .await;
    let body = renew_ok(&server, &browser, &[t1, t2]).await;
    assert_refused_item(&body["items"][0], "previews.grant_refused");
    assert!(body["items"][1]["expires_at"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn issue_preview_grants_handles_frame_by_surface_and_kind() {
    for rich in [false, true] {
        let server = Server::configured(|settings| {
            settings["previews"]["grant_key"] = json!(KEY_1);
            if !rich {
                settings["release"]["rich_previews"] = json!(false);
            }
        })
        .await;
        let (_, agent, task) = prepare(&server).await;
        let browser = create_password_session_ok(&server, DEVICE_A).await;
        let svg = store_inline(&server, &agent, &task, "logo.svg", b"<svg/>").await;
        let page = store_inline(&server, &agent, &task, "page.html", b"<p>Hi</p>").await;
        let svg_v = preview_json(&server, &browser, svg["id"].as_str().unwrap()).await;
        let page_v = preview_json(&server, &browser, page["id"].as_str().unwrap()).await;
        let issued = issue_ok(
            &server,
            &browser,
            &[
                (svg_v["version_id"].as_str().unwrap(), "frame"),
                (page_v["version_id"].as_str().unwrap(), "frame"),
            ],
        )
        .await;
        if rich {
            assert_eq!(issued["items"][0]["grant"]["scripts"], "off");
        } else {
            assert_refused_item(&issued["items"][0], "previews.purpose_not_offered");
        }
        assert_refused_item(&issued["items"][1], "previews.purpose_not_offered");
        let tab = issue_ok(
            &server,
            &browser,
            &[(svg_v["version_id"].as_str().unwrap(), "tab")],
        )
        .await;
        assert_refused_item(&tab["items"][0], "previews.purpose_not_offered");
        server.stop().await;
    }
}

pub(crate) async fn start_with_bob() -> Server {
    Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            settings["previews"]["grant_key"] = json!(KEY_1);
        },
    )
    .await
}

fn assert_issued_grant(item: &Value, public_url: &str, expected_preview: &Value) {
    assert!(item.get("refusal").is_none());
    let grant = &item["grant"];
    let token = grant["token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert_eq!(grant["address"], format!("{public_url}/previews/{token}/"));
    assert!(grant["expires_at"].is_string());
    assert!(grant.get("scripts").is_none(), "{grant}");
    assert!(grant.get("tab_key").is_none(), "{grant}");
    assert_eq!(&grant["preview"], expected_preview);
}

async fn seed_t1_previews(
    server: &Server,
    agent: &Value,
    task: &Value,
    browser: &Value,
) -> (Vec<Value>, Value) {
    let mut previews = Vec::new();
    for name in ["notes.md", "photo.png", "data.csv", "empty.pdf"] {
        let file = inline(server, agent, task, name).await;
        let id = file["id"].as_str().unwrap();
        // A grant answers the preview as it then stands, so dispatch must be done with it first.
        match name {
            "notes.md" | "photo.png" => {
                ready_state(server, browser, id).await;
            }
            _ => {}
        }
        previews.push(preview_json(server, browser, id).await);
    }
    let big = large_image(server, agent, task, ("big.png", 52_000_000)).await;
    let big_preview = preview_json(server, browser, big["file"]["id"].as_str().unwrap()).await;
    (previews, big_preview)
}

pub(crate) fn assert_refused_item(item: &Value, code: &str) {
    assert!(item.get("grant").is_none());
    assert_eq!(item["refusal"]["code"], code);
}

async fn erase_account(server: &Server, account_id: &str) {
    let db = server.open_database().await;
    let tx = db
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    let registry = ErasureRegistry::new(lorebay_storage::purge_functions(), vec![]).unwrap();
    erase(
        &tx,
        &registry,
        &[Erasure {
            scope: Scope {
                kind: ScopeKind::Account,
                id: account_id.parse().unwrap(),
            },
            tenant_id: None,
            space_id: None,
            cause: ErasureCause::Deletion,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn preview_in(server: &Server, caller: &Value, space: &str, file: &str) -> Value {
    let path = format!(
        "{}/files/{file}/versions/1/preview",
        namespace_space_path(space)
    );
    let response = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn preview_json(server: &Server, caller: &Value, file: &str) -> Value {
    let response = preview(server, caller, file, "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

pub(crate) async fn add_viewer(server: &Server, owner: &Value, username: &str) {
    let response = request(
        server,
        owner,
        Method::POST,
        &format!("{}/members", namespace_space_path(SPACE)),
        json!({"person": username, "role": "viewer"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
}

pub(crate) fn token_id(token: &str) -> Uuid {
    let raw = URL_SAFE_NO_PAD.decode(token).unwrap();
    Uuid::from_slice(&raw[..16]).unwrap()
}
