use chrono::{DateTime, TimeDelta, Utc};

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::agents::agent_files::helpers::prepare;
use crate::agents::agent_files::records::erase_version;
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, create_password_session_for,
    create_password_session_ok, namespace_space_path, request,
};
use crate::preview_grants::{KEY_1, add_viewer, assert_refused_item, post_grants, token_id};
use crate::previews::{preview, ready_state, store_inline};
use crate::previews_live::{PREVIEW_BASE, SVG_BYTES, start_bob_preview_server};

use crate::tasks::helpers::SPACE;

const ENDED: &str = "This preview has ended. Open the file again in Lorebay.";
const SCRIPTS_OFF_LINE: &str =
    "Scripts are off in this browser, so this page shows as it was saved.";

#[tokio::test]
async fn tab_renews_with_its_key_alone() {
    let server = start_bob_preview_server().await;
    let (_, agent, task) = prepare(&server).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let svg = store_inline(&server, &agent, &task, "logo.svg", SVG_BYTES).await;
    let state = ready_state(&server, &browser, svg["id"].as_str().unwrap()).await;
    let version = state["version_id"].as_str().unwrap();
    let tab = issue_tab(&server, &browser, version).await;
    let tab_tok = tab["token"].as_str().unwrap();
    let tab_key = tab["tab_key"].as_str().unwrap();
    assert_eq!(tab_key.len(), 64);
    assert!(tab.get("scripts").is_none());
    let frame_tok = issue_purpose(&server, &browser, version, "frame").await;
    let page = get_tab(&server, tab_tok, None).await;
    assert_eq!(page.status(), StatusCode::OK);
    assert!(!page.text().await.unwrap().contains(tab_key));
    assert_tab_refusals(&server, tab_tok, tab_key, &frame_tok).await;
    lapse_grant(&server, tab_tok, 10).await;
    lapse_grant(&server, &frame_tok, 10).await;
    assert_problem(
        get_live(&server, tab_tok).await,
        StatusCode::FORBIDDEN,
        "previews.grant_refused",
    )
    .await;
    assert_lapsed_tab(&server, tab_tok, &frame_tok).await;
    let revived = renew_tab(&server, tab_tok, Some(tab_key)).await;
    assert_eq!(revived.status(), StatusCode::NO_CONTENT);
    DateTime::parse_from_rfc3339(revived.headers()["lorebay-expires-at"].to_str().unwrap())
        .unwrap();
    assert_eq!(
        get_tab(&server, tab_tok, None).await.status(),
        StatusCode::OK
    );
    assert_eq!(get_live(&server, tab_tok).await.status(), StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn tab_refuses_after_access_version_or_session_ends() {
    let server = start_bob_preview_server().await;
    let (person, agent, task) = prepare(&server).await;
    let a = store_inline(&server, &agent, &task, "a.svg", SVG_BYTES).await;
    let b = store_inline(&server, &agent, &task, "b.svg", SVG_BYTES).await;
    add_viewer(&server, &person, "bob").await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let va = ready_state(&server, &bob, a["id"].as_str().unwrap()).await["version_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let vb = ready_state(&server, &bob, b["id"].as_str().unwrap()).await["version_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let ga = issue_tab(&server, &bob, &va).await;
    let gb = issue_tab(&server, &bob, &vb).await;
    let (ta, ka) = (
        ga["token"].as_str().unwrap(),
        ga["tab_key"].as_str().unwrap(),
    );
    let (tb, kb) = (
        gb["token"].as_str().unwrap(),
        gb["tab_key"].as_str().unwrap(),
    );
    let member = format!("{}/members/bob", namespace_space_path(SPACE));
    assert_eq!(
        request(
            &server,
            &person,
            Method::DELETE,
            &member,
            json!({"confirm": true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_refused_before_and_after_lapse(&server, ta, ka).await;
    add_viewer(&server, &person, "bob").await;
    assert_eq!(
        renew_tab(&server, ta, Some(ka)).await.status(),
        StatusCode::NO_CONTENT
    );
    lapse_grant(&server, ta, 10).await;
    assert_eq!(get_tab(&server, ta, None).await.status(), StatusCode::OK);
    erase_version(&server, &va).await;
    assert_tab_and_renewal_refused(&server, ta, ka).await;
    let sign_out = server
        .internal(Method::DELETE, "/v1/sign-in", "127.0.0.1")
        .bearer_auth(bob["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(sign_out.status(), StatusCode::OK);
    assert_refused_before_and_after_lapse(&server, tb, kb).await;
    server.stop().await;
}

#[tokio::test]
async fn tab_refuses_other_people() {
    let server = Server::restart_with_users_configured(
        TempDir::new().unwrap(),
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |settings| {
            settings["previews"]["grant_key"] = json!(KEY_1);
            settings["bases"]["previews"] = json!(PREVIEW_BASE);
        },
    )
    .await;
    let (_, agent, task) = prepare(&server).await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let svg = store_inline(&server, &agent, &task, "logo.svg", SVG_BYTES).await;
    let preview: Value = preview(&server, &alice, svg["id"].as_str().unwrap(), "1")
        .await
        .json()
        .await
        .unwrap();
    let version = preview["version_id"].as_str().unwrap();
    for namespace in ["team", "bob"] {
        let res = post_grants(
            &server,
            &bob,
            namespace,
            "",
            json!({"items": [{"version_id": version, "purpose": "tab"}]}),
        )
        .await;
        assert_eq!(res.status(), StatusCode::OK);
        let body: Value = res.json().await.unwrap();
        assert_refused_item(&body["items"][0], "not_found.generic");
    }
    server.stop().await;
}

async fn assert_tab_refusals(server: &Server, tab_tok: &str, tab_key: &str, frame_tok: &str) {
    for response in [
        renew_tab(server, tab_tok, None).await,
        renew_tab(server, tab_tok, Some("wrong")).await,
        renew_tab(server, frame_tok, Some(tab_key)).await,
    ] {
        assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
    }
    let still = server
        .client
        .get(format!(
            "{}/previews/edge/previews/{tab_tok}/still/240",
            server.public_url
        ))
        .header("host", "lorebay.test")
        .send()
        .await
        .unwrap();
    assert_problem(still, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_problem(
        get_tab(server, frame_tok, None).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn assert_lapsed_tab(server: &Server, tab_tok: &str, frame_tok: &str) {
    let lapsed = get_tab(server, tab_tok, None).await;
    assert_eq!(lapsed.status(), StatusCode::OK);
    let body = lapsed.text().await.unwrap();
    assert!(body.contains(r#"data-state="lapsed""#), "{body}");
    assert!(!body.contains("Preparing preview"), "{body}");
    assert!(!body.contains("Preview failed"), "{body}");
    assert!(!body.contains(SCRIPTS_OFF_LINE), "{body}");
    assert_problem(
        get_tab(server, frame_tok, None).await,
        StatusCode::FORBIDDEN,
        "previews.grant_refused",
    )
    .await;
}

async fn assert_refused_before_and_after_lapse(server: &Server, token: &str, key: &str) {
    assert_tab_and_renewal_refused(server, token, key).await;
    lapse_grant(server, token, 10).await;
    assert_tab_and_renewal_refused(server, token, key).await;
}

async fn assert_tab_and_renewal_refused(server: &Server, token: &str, key: &str) {
    for response in [
        get_tab(server, token, None).await,
        renew_tab(server, token, Some(key)).await,
    ] {
        let body = assert_problem(response, StatusCode::FORBIDDEN, "previews.grant_refused").await;
        assert_eq!(body["detail"], ENDED);
    }
}

async fn issue_tab(server: &Server, caller: &Value, version: &str) -> Value {
    let res = post_grants(
        server,
        caller,
        "team",
        "",
        json!({"items": [{"version_id": version, "purpose": "tab"}]}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = res.json().await.unwrap();
    body["items"][0]["grant"].clone()
}

async fn issue_purpose(server: &Server, caller: &Value, version: &str, purpose: &str) -> String {
    let res = post_grants(
        server,
        caller,
        "team",
        "",
        json!({"items": [{"version_id": version, "purpose": purpose}]}),
    )
    .await;
    assert_eq!(res.status(), StatusCode::OK);
    let body: Value = res.json().await.unwrap();
    body["items"][0]["grant"]["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn get_tab(server: &Server, token: &str, ua: Option<&str>) -> Response {
    let mut req = server
        .client
        .get(format!(
            "{}/previews/edge/previews/{token}/tab",
            server.public_url
        ))
        .header("host", "lorebay.test");
    if let Some(ua) = ua {
        req = req
            .header("sec-ch-ua", ua)
            .header("sec-ch-ua-platform", r#""Linux""#);
    }
    req.send().await.unwrap()
}

async fn get_live(server: &Server, token: &str) -> Response {
    server
        .client
        .get(format!(
            "{}/previews/edge/previews/{token}/live",
            server.public_url
        ))
        .header("host", "lorebay.test")
        .header("sec-fetch-dest", "iframe")
        .send()
        .await
        .unwrap()
}

async fn renew_tab(server: &Server, token: &str, key: Option<&str>) -> Response {
    let mut req = server
        .client
        .post(format!(
            "{}/previews/edge/previews/{token}/tab/renewals",
            server.public_url
        ))
        .header("host", "lorebay.test");
    if let Some(key) = key {
        req = req.header("lorebay-tab-key", key);
    }
    req.send().await.unwrap()
}

async fn lapse_grant(server: &Server, token: &str, minutes: i64) {
    server
        .set_timestamp_by_id(
            ("preview_grant", "expires_at"),
            token_id(token),
            (Utc::now() - TimeDelta::minutes(minutes)).fixed_offset(),
        )
        .await;
}
