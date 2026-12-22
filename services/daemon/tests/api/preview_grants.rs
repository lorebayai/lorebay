use std::time::Duration;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, TimeDelta, Utc};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
};
use reqwest::{Method, Response, StatusCode};
use sea_orm::{SqliteTransactionMode, TransactionOptions, TransactionTrait};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::agent_files::helpers::prepare;
use crate::agent_files::records::erase_version;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_ok, create_space, decode_claims, join_agent_in_space,
    namespace_space_path, password_session, request,
};
use crate::previews::{inline, large_image, preview};
use crate::tasks::helpers::{SPACE, create};

const DEVICE_B: &str = "Dw4NDAsKCQgHBgUEAwIBAAECAwQFBgcICQoLDA0ODxA";
const KEY_1: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const KEY_2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const KEY_3: &str = "3333333333333333333333333333333333333333333333333333333333333333";

async fn issue(server: &Server, caller: &Value, body: Value) -> Response {
    issue_in(server, caller, "team", body).await
}

async fn issue_in(server: &Server, caller: &Value, namespace: &str, body: Value) -> Response {
    server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/preview-grants"),
            "127.0.0.1",
        )
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}

async fn renew(server: &Server, caller: &Value, body: Value) -> Response {
    renew_in(server, caller, "team", body).await
}

async fn renew_in(server: &Server, caller: &Value, namespace: &str, body: Value) -> Response {
    server
        .internal(
            Method::POST,
            &format!("/v1/namespaces/{namespace}/preview-grants/renewals"),
            "127.0.0.1",
        )
        .bearer_auth(caller["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}

#[tokio::test]
async fn issue_preview_grants_grants_renditions_and_refuses_other_purposes() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["release"]["rich_previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let (previews, big_preview) = seed_t1_previews(&server, &agent, &task, &browser).await;
    let before = Utc::now();
    let v: Vec<_> = previews
        .iter()
        .map(|p| p["version_id"].as_str().unwrap())
        .collect();
    let unknown = Uuid::now_v7().to_string();
    let response = issue_renditions_and_purposes(
        &server,
        &browser,
        &[
            (v[0], "rendition"),
            (v[1], "rendition"),
            (big_preview["version_id"].as_str().unwrap(), "rendition"),
            (v[2], "rendition"),
            (v[3], "rendition"),
            (v[1], "media"),
            (v[1], "frame"),
            (&unknown, "rendition"),
            ("abc", "rendition"),
        ],
    )
    .await;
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
        assert_issued_grant(item, &server.public_url, before, expected);
    }
    assert_eq!(list[2]["grant"]["preview"]["state"], "failed");
    assert_eq!(list[2]["grant"]["preview"]["reason"], "over_limit");
    assert_refused_slice(&list[3..7], "previews.purpose_not_offered");
    assert_refused_slice(&list[7..9], "not_found.generic");
    let tab = issue_renditions_and_purposes(&server, &browser, &[(v[1], "tab")])
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_refused_item(&tab["items"][0], "previews.purpose_not_offered");
    server.stop().await;
}

#[tokio::test]
async fn issue_preview_grants_addresses_the_preview_base() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
        settings["bases"]["previews"] = json!("https://lorebay.test/previews/edge");
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    let version = preview_json(&server, &browser, notes["id"].as_str().unwrap()).await;
    let body: Value = issue(
        &server,
        &browser,
        json!({"items": [{"version_id": version["version_id"], "purpose": "rendition"}]}),
    )
    .await
    .json()
    .await
    .unwrap();
    let grant = &body["items"][0]["grant"];
    let token = grant["token"].as_str().unwrap();
    assert_eq!(
        grant["address"],
        format!("https://lorebay.test/previews/edge/previews/{token}/")
    );
    server.stop().await;
}

#[tokio::test]
async fn issue_and_renew_refuse_invalid_bodies() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, _, _) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let id = Uuid::now_v7().to_string();
    let many_items: Vec<_> = (0..101)
        .map(|_| json!({"version_id": id, "purpose": "rendition"}))
        .collect();
    let many_tokens: Vec<_> = (0..101).map(|_| "tok").collect();
    for (is_renew, body) in [
        (false, json!({"items": []})),
        (false, json!({"items": many_items})),
        (
            false,
            json!({"items": [{"version_id": id, "purpose": "poster"}]}),
        ),
        (
            false,
            json!({"items": [{"version_id": id, "purpose": "tab"}, {"version_id": id, "purpose": "rendition"}]}),
        ),
        (
            false,
            json!({"items": [{"version_id": id, "purpose": "rendition", "client_hints": {"ua": "x"}}]}),
        ),
        (true, json!({"tokens": []})),
        (true, json!({"tokens": many_tokens})),
    ] {
        let response = if is_renew {
            renew(&server, &browser, body).await
        } else {
            issue(&server, &browser, body).await
        };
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
        assert_problem(
            issue(&server, caller, json!({})).await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
        assert_problem(
            renew(&server, caller, json!({})).await,
            StatusCode::FORBIDDEN,
            "caller.browser_only",
        )
        .await;
    }
    assert_problem(
        issue_in(
            &server,
            &browser,
            "bob",
            json!({"items": [{"version_id": Uuid::now_v7(), "purpose": "rendition"}]}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        renew_in(&server, &browser, "bob", json!({"tokens": ["bad"]})).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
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
    let secret_file =
        store_in_space(&server, &agent, private_slug, &private_task, "secret.md").await;
    add_viewer(&server, &person, "bob").await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = sign_in_browser(&server, "bob", DEVICE_A).await;
    let team_v = preview_in(&server, &alice, SPACE, team_file["id"].as_str().unwrap()).await;
    let secret_v = preview_in(
        &server,
        &alice,
        private_slug,
        secret_file["id"].as_str().unwrap(),
    )
    .await;
    let alice_token = issue_one(&server, &alice, &secret_v).await;
    let bob_issue = issue_renditions(&server, &bob, &[&team_v, &secret_v]).await;
    let bob_token = bob_issue["items"][0]["grant"]["token"].as_str().unwrap();
    assert_refused_item(&bob_issue["items"][1], "not_found.generic");
    let bob_renew = renew_tokens(&server, &bob, &[bob_token, &alice_token]).await;
    assert!(bob_renew["items"][0]["expires_at"].is_string());
    assert_refused_item(&bob_renew["items"][1], "previews.grant_refused");
    let own_ns: Value = issue_in(
        &server,
        &bob,
        "bob",
        json!({"items": [{"version_id": team_v, "purpose": "rendition"}]}),
    )
    .await
    .json()
    .await
    .unwrap();
    assert_refused_item(&own_ns["items"][0], "not_found.generic");
    server.stop().await;
}

#[tokio::test]
async fn renew_preview_grants_renews_own_session_only() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let session_a = create_password_session_ok(&server, DEVICE_A).await;
    let session_b = create_password_session_ok(&server, DEVICE_B).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    let version = preview_json(&server, &session_a, notes["id"].as_str().unwrap()).await;
    let token = issue_one(&server, &session_a, version["version_id"].as_str().unwrap()).await;
    let before = Utc::now();
    let own: Value = renew(&server, &session_a, json!({"tokens": [&token]}))
        .await
        .json()
        .await
        .unwrap();
    assert_within_minute(own["items"][0]["expires_at"].as_str().unwrap(), before);
    let other: Value = renew(&server, &session_b, json!({"tokens": [&token]}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        other["items"][0]["refusal"]["code"],
        "previews.grant_refused"
    );
    let mut raw = URL_SAFE_NO_PAD.decode(&token).unwrap();
    let id_only = URL_SAFE_NO_PAD.encode(&raw[..16]);
    raw[16] ^= 1;
    let tampered = URL_SAFE_NO_PAD.encode(&raw);
    let mixed: Value = renew(
        &server,
        &session_a,
        json!({"tokens": [tampered, id_only, "bad", &token]}),
    )
    .await
    .json()
    .await
    .unwrap();
    for slot in &mixed["items"].as_array().unwrap()[..3] {
        assert_eq!(slot["refusal"]["code"], "previews.grant_refused");
    }
    assert!(mixed["items"][3]["expires_at"].is_string());
    let dup: Value = renew(&server, &session_a, json!({"tokens": [&token, &token]}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(dup["items"][0]["expires_at"], dup["items"][1]["expires_at"]);
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_refuse_after_access_or_version_ends() {
    let server = start_with_bob().await;
    let (person, agent, task) = prepare(&server).await;
    let a = inline(&server, &agent, &task, "a.md").await;
    let b = inline(&server, &agent, &task, "b.md").await;
    add_viewer(&server, &person, "bob").await;
    let bob = sign_in_browser(&server, "bob", DEVICE_A).await;
    let va = preview_in(&server, &bob, SPACE, a["id"].as_str().unwrap()).await;
    let vb = preview_in(&server, &bob, SPACE, b["id"].as_str().unwrap()).await;
    let issued = issue_renditions(&server, &bob, &[&va, &vb]).await;
    let ta = issued["items"][0]["grant"]["token"].as_str().unwrap();
    let tb = issued["items"][1]["grant"]["token"].as_str().unwrap();
    remove_member(&server, &person, "bob").await;
    let removed_renew = renew_tokens(&server, &bob, &[ta, tb]).await;
    assert_refused_item(&removed_renew["items"][0], "previews.grant_refused");
    assert_refused_item(&removed_renew["items"][1], "previews.grant_refused");
    let removed_issue = issue_renditions(&server, &bob, &[&va, &vb]).await;
    assert_refused_item(&removed_issue["items"][0], "not_found.generic");
    assert_refused_item(&removed_issue["items"][1], "not_found.generic");
    add_viewer(&server, &person, "bob").await;
    erase_version(&server, &va).await;
    let erased_issue = issue_renditions(&server, &bob, &[&va, &vb]).await;
    assert_refused_item(&erased_issue["items"][0], "not_found.generic");
    assert!(erased_issue["items"][1]["grant"].is_object());
    let erased_renew = renew_tokens(&server, &bob, &[ta, tb]).await;
    assert_refused_item(&erased_renew["items"][0], "previews.grant_refused");
    assert!(erased_renew["items"][1]["expires_at"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_refuse_an_ended_browser_session() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, _, _) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let sign_out = server
        .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(sign_out.status(), StatusCode::OK);
    assert_problem(
        issue(
            &server,
            &browser,
            json!({"items": [{"version_id": Uuid::now_v7(), "purpose": "rendition"}]}),
        )
        .await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    assert_problem(
        renew(&server, &browser, json!({"tokens": ["bad"]})).await,
        StatusCode::UNAUTHORIZED,
        "session.ended",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn preview_grants_answer_internal_without_a_grant_key() {
    let server = Server::configured(|settings| settings["release"]["previews"] = json!(true)).await;
    let (_, _, _) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    assert_problem(
        issue(
            &server,
            &browser,
            json!({"items": [{"version_id": Uuid::now_v7(), "purpose": "rendition"}]}),
        )
        .await,
        StatusCode::INTERNAL_SERVER_ERROR,
        "server.internal",
    )
    .await;
    assert_problem(
        renew(&server, &browser, json!({"tokens": ["bad"]})).await,
        StatusCode::INTERNAL_SERVER_ERROR,
        "server.internal",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn renewal_revives_a_lapsed_grant_across_one_rotation() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    let version = preview_json(&server, &browser, notes["id"].as_str().unwrap()).await;
    let token = issue_one(&server, &browser, version["version_id"].as_str().unwrap()).await;
    let grant_id = token_id(&token);
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            grant_id,
            (Utc::now() - TimeDelta::minutes(10)).fixed_offset(),
        )
        .await;
    let before = Utc::now();
    let revived: Value = renew(&server, &browser, json!({"tokens": [&token]}))
        .await
        .json()
        .await
        .unwrap();
    assert_within_minute(revived["items"][0]["expires_at"].as_str().unwrap(), before);
    let dir = server.stop().await;
    let server = Server::restart_configured(dir, |settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_2);
        settings["previews"]["grant_key_previous"] = json!(KEY_1);
    })
    .await;
    let before = Utc::now();
    let rotated: Value = renew(&server, &browser, json!({"tokens": [&token]}))
        .await
        .json()
        .await
        .unwrap();
    assert_within_minute(rotated["items"][0]["expires_at"].as_str().unwrap(), before);
    let dir = server.stop().await;
    let server = Server::restart_configured(dir, |settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_3);
        settings["previews"]["grant_key_previous"] = json!(KEY_2);
    })
    .await;
    let retired: Value = renew(&server, &browser, json!({"tokens": [&token]}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        retired["items"][0]["refusal"]["code"],
        "previews.grant_refused"
    );
    server.stop().await;
}

#[tokio::test]
async fn account_deletion_purges_its_grants() {
    let server = start_with_bob().await;
    let (person, agent, task) = prepare(&server).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    add_viewer(&server, &person, "bob").await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = sign_in_browser(&server, "bob", DEVICE_A).await;
    let version = preview_in(&server, &alice, SPACE, notes["id"].as_str().unwrap()).await;
    let alice_tok = issue_one(&server, &alice, &version).await;
    let bob_tok = issue_one(&server, &bob, &version).await;
    assert!(
        renew_tokens(&server, &alice, &[&alice_tok]).await["items"][0]["expires_at"].is_string()
    );
    assert!(renew_tokens(&server, &bob, &[&bob_tok]).await["items"][0]["expires_at"].is_string());
    let account_id = decode_claims(alice["access_token"].as_str().unwrap())["sub"]
        .as_str()
        .unwrap()
        .to_owned();
    erase_account(&server, &account_id).await;
    let reissued = issue_renditions(&server, &alice, &[&version]).await;
    assert_refused_item(&reissued["items"][0], "not_found.generic");
    timeout(TEST_TIMEOUT, async {
        loop {
            let res = renew_tokens(&server, &alice, &[&alice_tok]).await;
            if res["items"][0]["refusal"]["code"] == "previews.grant_refused" {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    let bob_after = renew_tokens(&server, &bob, &[&bob_tok]).await;
    assert!(bob_after["items"][0]["expires_at"].is_string());
    server.stop().await;
}

#[tokio::test]
async fn retention_deletes_grants_a_day_after_they_lapse() {
    let server = Server::configured(|settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let notes = inline(&server, &agent, &task, "notes.md").await;
    let version = preview_json(&server, &browser, notes["id"].as_str().unwrap()).await;
    let v_id = version["version_id"].as_str().unwrap();
    let t1 = issue_one(&server, &browser, v_id).await;
    let t2 = issue_one(&server, &browser, v_id).await;
    let now = Utc::now();
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            token_id(&t1),
            (now - TimeDelta::hours(25)).fixed_offset(),
        )
        .await;
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            token_id(&t2),
            (now - TimeDelta::hours(23)).fixed_offset(),
        )
        .await;
    let dir = server.stop().await;
    let mut server = Server::restart_configured(dir, |settings| {
        settings["release"]["previews"] = json!(true);
        settings["previews"]["grant_key"] = json!(KEY_1);
    })
    .await;
    server
        .wait_for_worker_event("retention sweep finished")
        .await;
    let body: Value = renew(&server, &browser, json!({"tokens": [t1, t2]}))
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        body["items"][0]["refusal"]["code"],
        "previews.grant_refused"
    );
    assert!(body["items"][1]["expires_at"].is_string());
    server.stop().await;
}

async fn start_with_bob() -> Server {
    Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            settings["release"]["previews"] = json!(true);
            settings["previews"]["grant_key"] = json!(KEY_1);
        },
    )
    .await
}

async fn issue_renditions_and_purposes(
    server: &Server,
    caller: &Value,
    items: &[(&str, &str)],
) -> Response {
    let payload: Vec<_> = items
        .iter()
        .map(|(version_id, purpose)| json!({"version_id": version_id, "purpose": purpose}))
        .collect();
    issue(server, caller, json!({"items": payload})).await
}

async fn issue_renditions(server: &Server, caller: &Value, versions: &[&str]) -> Value {
    let items: Vec<_> = versions.iter().map(|id| (*id, "rendition")).collect();
    let response = issue_renditions_and_purposes(server, caller, &items).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn renew_tokens(server: &Server, caller: &Value, tokens: &[&str]) -> Value {
    let response = renew(server, caller, json!({"tokens": tokens})).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

fn assert_issued_grant(
    item: &Value,
    public_url: &str,
    before: DateTime<Utc>,
    expected_preview: &Value,
) {
    assert!(item.get("refusal").is_none());
    let grant = &item["grant"];
    let token = grant["token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    assert_eq!(grant["address"], format!("{public_url}/previews/{token}/"));
    assert_within_minute(grant["expires_at"].as_str().unwrap(), before);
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
        previews.push(preview_json(server, browser, file["id"].as_str().unwrap()).await);
    }
    let big = large_image(server, agent, task).await;
    let big_preview = preview_json(server, browser, big["file"]["id"].as_str().unwrap()).await;
    (previews, big_preview)
}

fn assert_refused_slice(items: &[Value], code: &str) {
    for item in items {
        assert_refused_item(item, code);
    }
}

fn assert_refused_item(item: &Value, code: &str) {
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

async fn preview_json(server: &Server, caller: &Value, file: &str) -> Value {
    let response = preview(server, caller, file, "1").await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn preview_in(server: &Server, caller: &Value, space: &str, file: &str) -> String {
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
    response.json::<Value>().await.unwrap()["version_id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn issue_one(server: &Server, caller: &Value, version_id: &str) -> String {
    let res = issue(
        server,
        caller,
        json!({"items": [{"version_id": version_id, "purpose": "rendition"}]}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    res.json::<Value>().await.unwrap()["items"][0]["grant"]["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn store_in_space(
    server: &Server,
    agent: &Value,
    space: &str,
    task: &Value,
    name: &str,
) -> Value {
    let response = request(
        server,
        agent,
        Method::POST,
        &format!(
            "{}/tasks/{}/upload",
            namespace_space_path(space),
            task["task_id"].as_str().unwrap()
        ),
        json!({"name": name, "size": 2, "description": "Preview source", "content": "b2s=", "encoding": "base64"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn sign_in_browser(server: &Server, username: &str, device: &str) -> Value {
    let response = server
        .create_session(
            "127.0.0.1",
            Some(device),
            None,
            password_session(username, TEST_PASSWORD),
        )
        .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn add_viewer(server: &Server, owner: &Value, username: &str) {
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

async fn remove_member(server: &Server, owner: &Value, username: &str) {
    let response = request(
        server,
        owner,
        Method::DELETE,
        &format!("{}/members/{username}", namespace_space_path(SPACE)),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

fn token_id(token: &str) -> Uuid {
    let raw = URL_SAFE_NO_PAD.decode(token).unwrap();
    Uuid::from_slice(&raw[..16]).unwrap()
}

fn assert_within_minute(expires_at: &str, before: DateTime<Utc>) {
    let parsed = DateTime::parse_from_rfc3339(expires_at)
        .unwrap()
        .with_timezone(&Utc);
    let delta = parsed - before;
    assert!(
        delta > TimeDelta::seconds(50) && delta <= TimeDelta::seconds(62),
        "{expires_at}"
    );
}
