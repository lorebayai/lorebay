use std::collections::BTreeMap;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use lorebay_notifications::{Category, Config, UnsubscribeKeys, unsubscribe_token};
use lorebay_testkit::{MailStub, RecordedMail};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    DEVICE_A, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem,
    create_password_session_ok, create_space, decode_claims, login, password_session, request,
};
use crate::tasks::helpers as task_helpers;

const PATH: &str = "/v1/me/notification-settings";
const KEY_B64: &str = "BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc";
const UNVAL: StatusCode = StatusCode::UNPROCESSABLE_ENTITY;

#[tokio::test]
async fn notification_settings_without_email_refuses_after_auth() {
    let (s, alice, agent) = task_helpers::setup().await;
    assert_settings_auth_first(&s, &agent).await;
    let tok = alice["access_token"].as_str().unwrap();
    let off = Some(json!({"waiting_on_you": "off"}));
    let unsub = Some(json!({"unsubscribe_token": "tok"}));
    for (int, m, bearer, body) in [
        (true, Method::GET, None, None),
        (true, Method::GET, Some(tok), None),
        (true, Method::PATCH, None, unsub.clone()),
        (true, Method::PATCH, Some(tok), off),
        (false, Method::PATCH, None, unsub),
    ] {
        let res = send_raw(&s, m, int, bearer, body).await.unwrap();
        let err = assert_problem(res, StatusCode::NOT_IMPLEMENTED, NOT_SUP).await;
        assert_eq!(err["detail"], "This Lorebay server doesn't support email.");
    }
    s.stop().await;
}

const NOT_SUP: &str = "server.feature_unsupported";

async fn assert_settings_auth_first(s: &Server, agent: &Value) {
    let agent_tok = agent["access_token"].as_str();
    for m in [Method::GET, Method::PATCH] {
        let body = (m == Method::PATCH).then(|| json!({"waiting_on_you": "off"}));
        for auth in ["Bearer not-a-token", "Basic eA=="] {
            let mut req = s
                .internal(m.clone(), PATH, "127.0.0.1")
                .header("authorization", auth);
            if let Some(ref p) = body {
                req = req.json(p);
            }
            let res = req.send().await.unwrap();
            assert_eq!(
                res.headers()
                    .get("www-authenticate")
                    .and_then(|v| v.to_str().ok()),
                Some("Bearer")
            );
            assert_problem(res, StatusCode::UNAUTHORIZED, "auth.unauthorized").await;
        }
        assert_problem(
            send_raw(s, m, false, agent_tok, body).await.unwrap(),
            StatusCode::FORBIDDEN,
            "caller.person_only",
        )
        .await;
    }
}

#[tokio::test]
async fn notification_settings_and_signed_out_unsubscribe() -> Result<()> {
    let (stub, issuer) = (MailStub::start().await?, TestIssuer::start().await?);
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let url = stub.base_url().unwrap();
    let iss = issuer.settings();
    let s =
        Server::configured_with_users(&users, |c| configure_email(c, &url, Some(&iss), true, "2s"))
            .await;
    let alice = create_password_session_ok(&s, DEVICE_A).await;
    let bob_res = s
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session("bob", TEST_PASSWORD),
        )
        .await;
    assert_eq!(bob_res.status(), StatusCode::CREATED);
    let (bob, cli): (Value, Value) = (
        bob_res.json().await.unwrap(),
        login(&s, TEST_USERNAME).await,
    );
    let key = Uuid::now_v7().to_string();
    let tz = s
        .internal(Method::PATCH, "/v1/me/profile", "127.0.0.1")
        .header("Idempotency-Key", key)
        .bearer_auth(alice["access_token"].as_str().unwrap());
    tz.json(&json!({"time_zone": "Europe/Berlin"}))
        .send()
        .await?
        .error_for_status()?;
    assert_defaults_and_validation(&s, &alice, &cli).await?;
    assert_atomic_update_and_isolation(&s, &alice, &bob).await?;
    assert_digest_token_unsubscribe(&s, &issuer, &stub, (&alice, &cli), &bob).await?;
    s.stop().await;
    Ok(())
}

#[tokio::test]
async fn security_only_server_refuses_activity_unsubscribe_token() -> Result<()> {
    let stub = MailStub::start().await?;
    let url = stub.base_url().unwrap();
    let s = Server::configured_with_users(&[(TEST_USERNAME, TEST_PASSWORD)], |c| {
        configure_email(c, &url, None, false, "10s")
    })
    .await;
    let alice = create_password_session_ok(&s, DEVICE_A).await;
    assert_eq!(
        get_settings(&s, &alice, true).await?["always_sent"],
        "Security."
    );
    let id = Uuid::parse_str(
        decode_claims(alice["access_token"].as_str().unwrap())["sub"]
            .as_str()
            .context("sub")?,
    )?;
    let cfg = Config::builder()
        .unsubscribe_keys(BTreeMap::from([(1_u8, KEY_B64.to_owned().into())]))
        .build();
    let keys = UnsubscribeKeys::from_config(&cfg)?.context("keys")?;
    let res = send_patch(
        &s,
        None,
        false,
        json!({"unsubscribe_token": unsubscribe_token(&keys, id, Category::Digest)?}),
    )
    .await?;
    assert_problem(res, UNVAL, "notifications.unsubscribe_token_invalid").await;
    s.stop().await;
    Ok(())
}

async fn assert_defaults_and_validation(s: &Server, alice: &Value, cli: &Value) -> Result<()> {
    let expected = json!({
        "waiting_on_you": "on",
        "digest": {"frequency": "daily", "hour": "08:00", "skip_quiet_days": "on", "time_zone": "Europe/Berlin"},
        "always_sent": "Security."
    });
    assert_eq!(get_settings(s, alice, true).await?, expected);
    assert_eq!(get_settings(s, cli, false).await?, expected);
    let bad_list = json!([{"digest":{"hour":"08:30"}},{"digest":{"hour":"8:00"}},{"digest":{"hour":"24:00"}},{"digest":{"hour":null}},{"digest":{"hour":8}},{"digest":{"frequency":"monthly"}},{"digest":{"skip_quiet_days":true}},{"digest":{"time_zone":"UTC"}},{"always_sent":"none"},{"unsubscribe_token":"tok"},{"unknown":"x"}]);
    for bad in bad_list.as_array().unwrap() {
        val_err(s, Some(alice), true, bad.clone()).await?;
    }
    val_err(s, None, true, json!({"waiting_on_you": "off"})).await?;
    let tok = alice["access_token"].as_str().unwrap();
    let r1 = ct_call(s, tok, "text/plain", "nope").await?;
    assert_problem(
        r1,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "validation.unsupported_media_type",
    )
    .await;
    let r2 = ct_call(s, tok, "application/json", "{").await?;
    assert_problem(r2, StatusCode::BAD_REQUEST, "validation.malformed").await;
    assert_eq!(get_settings(s, alice, true).await?, expected);
    Ok(())
}

async fn ct_call(s: &Server, tok: &str, ct: &str, b: &'static str) -> Result<Response> {
    let req = s
        .internal(Method::PATCH, PATH, "127.0.0.1")
        .bearer_auth(tok);
    Ok(req.header("content-type", ct).body(b).send().await?)
}

async fn val_err(s: &Server, tok: Option<&Value>, int: bool, body: Value) -> Result<()> {
    assert_problem(
        send_patch(s, tok, int, body).await?,
        UNVAL,
        "validation.failed",
    )
    .await;
    Ok(())
}

async fn assert_atomic_update_and_isolation(s: &Server, alice: &Value, bob: &Value) -> Result<()> {
    let body = json!({"waiting_on_you": "off", "digest": {"frequency": "weekly", "hour": "14:00", "skip_quiet_days": "off"}});
    let updated = patch_ok(s, Some(alice), true, body).await?;
    assert_eq!(
        updated,
        json!({
            "outcome": "done",
            "waiting_on_you": "off",
            "digest": {"frequency": "weekly", "hour": "14:00", "skip_quiet_days": "off", "time_zone": "Europe/Berlin"},
            "always_sent": "Security."
        })
    );
    assert_eq!(patch_ok(s, Some(alice), true, json!({})).await?, updated);
    expect_prefs(&get_settings(s, bob, true).await?, "on", "daily", "08:00");
    Ok(())
}

fn expect_prefs(v: &Value, req: &str, freq: &str, hour: &str) {
    assert_eq!(
        (
            v["waiting_on_you"].as_str(),
            v["digest"]["frequency"].as_str(),
            v["digest"]["hour"].as_str()
        ),
        (Some(req), Some(freq), Some(hour))
    );
}

async fn assert_digest_token_unsubscribe(
    s: &Server,
    issuer: &TestIssuer,
    stub: &MailStub,
    alice: (&Value, &Value),
    bob: &Value,
) -> Result<()> {
    let (carol, mail) = receive_digest_email(s, issuer, stub, alice.1).await?;
    let link = mail.fields.get("h:List-Unsubscribe").context("hdr")?;
    let tok = Url::parse(link.trim_matches(['<', '>']))?
        .query_pairs()
        .find_map(|(k, v)| (k == "token").then(|| v.into_owned()))
        .context("tok")?;
    for bad in [
        json!({"unsubscribe_token": format!("{tok}x")}),
        json!({"unsubscribe_token": "bad"}),
    ] {
        for int in [false, true] {
            let res = send_patch(s, None, int, bad.clone()).await?;
            assert_problem(res, UNVAL, "notifications.unsubscribe_token_invalid").await;
        }
    }
    let bad_toks =
        json!([{}, {"unsubscribe_token": ""}, {"unsubscribe_token": tok, "waiting_on_you": "off"}]);
    for bad in bad_toks.as_array().unwrap() {
        val_err(s, None, false, bad.clone()).await?;
    }
    for int in [false, true] {
        let done = patch_ok(s, None, int, json!({"unsubscribe_token": tok})).await?;
        assert_eq!(done, json!({"outcome": "done", "category": "digest"}));
    }
    expect_prefs(&get_settings(s, &carol, true).await?, "on", "off", "08:00");
    assert_eq!(
        get_settings(s, alice.0, true).await?["waiting_on_you"],
        "off"
    );
    assert_eq!(
        get_settings(s, bob, true).await?["digest"]["frequency"],
        "daily"
    );
    expect_prefs(
        &patch_ok(s, Some(&carol), true, json!({"digest": {"hour": "18:00"}})).await?,
        "on",
        "off",
        "18:00",
    );
    expect_prefs(
        &patch_ok(
            s,
            Some(&carol),
            true,
            json!({"digest": {"frequency": "daily"}}),
        )
        .await?,
        "on",
        "daily",
        "18:00",
    );
    Ok(())
}

async fn receive_digest_email(
    s: &Server,
    issuer: &TestIssuer,
    stub: &MailStub,
    alice: &Value,
) -> Result<(Value, RecordedMail)> {
    let jwt = issuer
        .sign(&json!({"sub": "carol-sub", "email": "carol@example.com", "email_verified": true}))?;
    let p = s.hosted_profile(&jwt).await?;
    let carol_auth = json!({"access_token": jwt});
    link_org(
        s,
        p["id"].as_str().unwrap(),
        p["username"].as_str().unwrap(),
        "member",
    )
    .await?;
    let before = stub.messages().len();
    let slug = create_space(s, alice, "Digest space").await["slug"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = format!("/v1/namespaces/team/spaces/{slug}/members");
    let mem = json!({"person": p["username"], "role": "contributor"});
    ensure!(request(s, alice, Method::POST, &path, mem).await.status() == StatusCode::CREATED);
    let is_digest = |m: &RecordedMail| {
        m.domain == "act.example.com"
            && m.to.as_deref() == Some("carol@example.com")
            && m.subject
                .as_deref()
                .is_some_and(|x| x.to_ascii_lowercase().contains("digest"))
    };
    let mail = timeout(TEST_TIMEOUT, async {
        loop {
            if let Some(m) = stub.messages().into_iter().skip(before).find(is_digest) {
                return m;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("digest email timeout")?;
    Ok((carol_auth, mail))
}

fn configure_email(c: &mut Value, url: &Url, issuer: Option<&Value>, act: bool, digest: &str) {
    c["release"]["inbox"] = json!(true);
    c["bases"]["web"] = json!("https://lorebay.example.com");
    c["notifications"]["unsubscribe_keys"] = json!({"1": KEY_B64});
    c["timers"]["digest"] = json!(digest);
    if let Some(iss) = issuer {
        c["identity"]["sign_up"] = json!("open");
        c["identity"]["issuers"] = json!([iss]);
    }
    c["notifier"] = json!({"adapter": "mailgun", "security_from": "sec@sec.example.com", "security_key": "sec-k", "mailgun_api_url": url.as_str()});
    if act {
        c["notifier"]["activity_from"] = json!("act@act.example.com");
        c["notifier"]["activity_key"] = json!("act-k");
    }
}

async fn send_raw(
    s: &Server,
    m: Method,
    int: bool,
    tok: Option<&str>,
    body: Option<Value>,
) -> Result<Response> {
    let mut req = if int {
        s.internal(m, PATH, "127.0.0.1")
    } else {
        s.client.request(m, format!("{}{PATH}", s.api_base()))
    };
    if let Some(t) = tok {
        req = req.bearer_auth(t);
    }
    if let Some(b) = body {
        req = req.json(&b);
    }
    Ok(req.send().await?)
}

async fn get_settings(s: &Server, tokens: &Value, int: bool) -> Result<Value> {
    let res = send_raw(s, Method::GET, int, tokens["access_token"].as_str(), None).await?;
    Ok(res.error_for_status()?.json().await?)
}

async fn send_patch(s: &Server, t: Option<&Value>, int: bool, b: Value) -> Result<Response> {
    let tok = t.and_then(|v| v["access_token"].as_str());
    send_raw(s, Method::PATCH, int, tok, Some(b)).await
}

async fn patch_ok(s: &Server, t: Option<&Value>, int: bool, b: Value) -> Result<Value> {
    Ok(send_patch(s, t, int, b)
        .await?
        .error_for_status()?
        .json()
        .await?)
}
