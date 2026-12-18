use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use futures_util::stream::{self, BoxStream, StreamExt};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lorebay_core::{Hint, LiveBus, LiveBusCapabilities, LiveMessage, Presence};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_notifications::purge_functions as notification_purge_functions;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
    purge_functions as storage_purge_functions,
};
use lorebay_testkit::{MailStub, RecordedMail};
use reqwest::{Method, StatusCode};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    Directory, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, assert_problem, create_space,
    decode_claims, login, request,
};

#[tokio::test]
async fn get_inbox_counts_answers_browser_session() {
    let server = Server::configured_with_users(
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["release"]["inbox"] = json!(true);
        },
    )
    .await;
    let device = URL_SAFE_NO_PAD.encode([1_u8; 32]);
    let mut sessions = Vec::new();
    for username in [TEST_USERNAME, "bob"] {
        let body = json!({"method": "password", "login": username, "password": TEST_PASSWORD});
        let response = server
            .create_session("127.0.0.1", Some(&device), None, body)
            .await;
        assert_eq!(response.status(), StatusCode::CREATED);
        sessions.push(response.json::<Value>().await.unwrap());
    }
    let access = sessions[0]["access_token"].as_str().unwrap();
    for namespace in ["team", TEST_USERNAME] {
        wait_for_unread(&server, access, namespace, 1)
            .await
            .unwrap();
    }
    let bob = sessions[1]["access_token"].as_str().unwrap();
    let document: Value = server
        .internal(Method::GET, "/openapi.json", "127.0.0.1")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert!(document["paths"]["/v1/namespaces/{namespace}/inbox/counts"]["get"].is_object());
    assert_inbox_caller_boundaries(&server, access, bob).await;
    assert_inbox_release_gate(server, access).await;
}

async fn assert_inbox_caller_boundaries(server: &Server, access: &str, bob: &str) {
    let path = "/api/v1/namespaces/team/inbox/counts";
    assert_problem(
        server
            .json(Method::GET, path, Value::Null, Some(access))
            .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let response = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{TEST_USERNAME}/inbox/counts"),
            "127.0.0.1",
        )
        .bearer_auth(bob)
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    assert_inbox_nonbrowser_callers(server).await;
}

async fn assert_inbox_nonbrowser_callers(server: &Server) {
    let cli = server.tokens().await;
    let agent = server.authorize_agent("counts-agent").await;
    for (tokens, code) in [
        (cli, "caller.browser_only"),
        (agent.tokens, "caller.person_only"),
    ] {
        let access = tokens["access_token"].as_str().unwrap();
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(access)
            .send()
            .await
            .unwrap();
        let problem = assert_problem(response, StatusCode::FORBIDDEN, code).await;
        if code == "caller.browser_only" {
            assert_eq!(
                problem["detail"],
                format!(
                    "This runs only in a browser signed in to {}.",
                    server.public_url
                )
            );
        }
        let response = server
            .json(
                Method::GET,
                "/api/v1/namespaces/team/inbox/counts",
                Value::Null,
                Some(access),
            )
            .await;
        assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}

async fn assert_inbox_release_gate(server: Server, access: &str) {
    let server = Server::restart(server.stop().await).await;
    for (bearer, status, code) in [
        (
            access,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        ),
        ("bad", StatusCode::UNAUTHORIZED, "auth.unauthorized"),
    ] {
        let response = server
            .internal(Method::GET, "/v1/namespaces/team/inbox/counts", "127.0.0.1")
            .bearer_auth(bearer)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        let problem = response.json::<Value>().await.unwrap();
        assert_eq!(problem["code"], code);
        if status == StatusCode::NOT_IMPLEMENTED {
            assert_eq!(problem["exit_code"], 7);
        }
    }
    server.stop().await;
}

const POLL: Duration = Duration::from_millis(25);
struct NoopBus;
impl LiveBus for NoopBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        LiveBusCapabilities {
            multi_replica: false,
        }
    }
    fn publish<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn drain<'a>(&'a self, _: &'a Database, _: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn announce(&self, _: Presence) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        Box::pin(async { Ok(stream::pending().boxed()) })
    }
}

#[tokio::test]
async fn inbox_fills_survives_restart_and_erases_with_space() -> Result<()> {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let cfg = |c: &mut Value| {
        c["release"]["inbox"] = json!(true);
        c["identity"]["sign_up"] = json!("open");
    };
    let server = Server::configured_with_users(&users, cfg).await;
    let disc: Value = server.get("/v1/discovery").await.json().await?;
    assert_eq!(disc["capabilities"]["notifier_channels"], json!([]));

    let alice = login(&server, TEST_USERNAME).await;
    let dev = URL_SAFE_NO_PAD.encode([1_u8; 32]);
    let bob_r = server
        .create_session(
            "127.0.0.1",
            Some(&dev),
            None,
            json!({"method": "password", "login": "bob", "password": TEST_PASSWORD}),
        )
        .await;
    ensure!(bob_r.status() == StatusCode::CREATED);
    let bob = bob_r.json::<Value>().await?;
    let tok = bob["access_token"].as_str().context("bob access_token")?;
    let sub = decode_claims(tok)["sub"]
        .as_str()
        .context("bob sub claim")?
        .to_owned();
    let bob_id = Uuid::parse_str(&sub)?;
    wait_for_unread(&server, tok, "team", 1).await?;

    let sp = create_space(&server, &alice, "Team updates").await;
    let sp_id = Uuid::parse_str(sp["id"].as_str().context("space id")?)?;
    add_member(
        &server,
        &alice,
        sp["slug"].as_str().context("space slug")?,
        "bob",
    )
    .await?;
    wait_for_unread(&server, tok, "team", 2).await?;
    let db = server.open_database().await;
    let tid = team_tenant_id(&db).await?;
    let counts = (
        count_rows(&db, "notification_delivery", None, None, None).await?,
        count_rows(&db, "notification", Some(bob_id), Some(tid), None).await?,
        count_rows(&db, "notification", Some(bob_id), None, Some(sp_id)).await?,
    );
    assert_eq!(counts, (0, 2, 1));
    db.close().await?;

    let server = Server::restart_with_users_configured(server.stop().await, &users, cfg).await;
    sleep(Duration::from_millis(250)).await;
    assert_eq!(unread_count(&server, tok, "team").await?, 2);
    let dir = server.stop().await;
    erase_space(&dir, tid, sp_id).await?;
    let server = Server::restart_with_users_configured(dir, &users, cfg).await;
    wait_for_unread(&server, tok, "team", 1).await?;
    wait_for_space_notifs(&server, bob_id, sp_id, 0).await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn mailgun_delivers_updates_security_notice_digest_cadence_and_deleted_settings() -> Result<()>
{
    let (issuer, stub) = (TestIssuer::start().await?, MailStub::start().await?);
    let (stub_url, iss) = (stub.base_url()?, issuer.settings());
    let server = Server::configured(|c| mailgun_cfg(c, &iss, &stub_url, Some("3s"))).await;
    let disc: Value = server.get("/v1/discovery").await.json().await?;
    assert_eq!(disc["capabilities"]["notifier_channels"], json!(["email"]));

    let alice = login(&server, TEST_USERNAME).await;
    let claims =
        json!({"sub": "bob-mailgun-sub", "email": "bob@example.com", "email_verified": true});
    let jwt = issuer.sign(&claims)?;
    hosted_device(&server, &jwt, 1).await?;
    let prof: Value = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(&jwt)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let bob_raw = prof["id"].as_str().context("bob profile id")?;
    let bob_id = Uuid::parse_str(bob_raw)?;
    link_org(&server, bob_raw, "bob", "member").await?;

    hosted_device(&server, &issuer.sign(&claims)?, 2).await?;
    wait_for_mail(&stub, 0, "sec.example.com", "bob@example.com").await?;

    let server =
        send_digest_after_space(server, &alice, bob_id, ("Digest updates", 0), (&iss, &stub))
            .await?;
    let db = server.open_database().await;
    assert_one_digest_per_period(&db, bob_id).await?;
    db.close().await?;

    set_zone(&server, &jwt, "Europe/Berlin").await?;
    let dir = server.stop().await;
    delete_digest_setting(&dir, bob_id).await?;
    let server = Server::restart_configured(dir, |c| {
        c["release"]["inbox"] = json!(true);
        c["identity"]["sign_up"] = json!("open");
        c["identity"]["issuers"] = json!([iss]);
    })
    .await;
    let db = server.open_database().await;
    assert_berlin_slot(&db, bob_id).await?;
    db.close().await?;

    let dir = server.stop().await;
    delete_digest_setting(&dir, bob_id).await?;
    let before = stub.messages().len();
    let server =
        Server::restart_configured(dir, |c| mailgun_cfg(c, &iss, &stub_url, Some("3s"))).await;
    let server = send_digest_after_space(
        server,
        &alice,
        bob_id,
        ("After reset", before),
        (&iss, &stub),
    )
    .await?;
    server.stop().await;
    Ok(())
}

async fn send_digest_after_space(
    server: Server,
    alice: &Value,
    bob_id: Uuid,
    step: (&str, usize),
    env: (&Value, &MailStub),
) -> Result<Server> {
    let ((name, before), (iss, stub)) = (step, env);
    let url = stub.base_url()?;
    let sp = create_space(&server, alice, name).await;
    add_member(
        &server,
        alice,
        sp["slug"].as_str().context("sp slug")?,
        "bob",
    )
    .await?;
    let sid = Uuid::parse_str(sp["id"].as_str().context("sp id")?)?;
    wait_for_space_notifs(&server, bob_id, sid, 1).await?;
    wait_digest_due(&server, bob_id).await?;
    let srv = Server::restart_configured(server.stop().await, |c| {
        mailgun_cfg(c, iss, &url, Some("3s"))
    })
    .await;
    wait_for_mail(stub, before, "act.example.com", "bob@example.com").await?;
    Ok(srv)
}

fn mailgun_cfg(c: &mut Value, iss: &Value, stub_url: &Url, digest: Option<&str>) {
    c["release"]["inbox"] = json!(true);
    c["release"]["web_api"] = json!(true);
    c["release"]["profile"] = json!(true);
    c["identity"]["sign_up"] = json!("open");
    c["identity"]["issuers"] = json!([iss]);
    c["bases"]["web"] = json!("https://lorebay.example.com");
    c["notifications"]["unsubscribe_keys"] = json!({"1": URL_SAFE_NO_PAD.encode([7_u8; 32])});
    if let Some(d) = digest {
        c["timers"]["digest"] = json!(d);
    }
    c["notifier"] = json!({"adapter": "mailgun", "security_from": "sec@sec.example.com", "security_key": "sec-k", "activity_from": "act@act.example.com", "activity_key": "act-k", "transactional_from": "txn@txn.example.com", "transactional_key": "txn-k", "mailgun_api_url": stub_url.as_str()});
}

async fn add_member(server: &Server, owner: &Value, space: &str, person: &str) -> Result<()> {
    let path = format!("/v1/namespaces/team/spaces/{space}/members");
    let r = request(
        server,
        owner,
        Method::POST,
        &path,
        json!({"person": person, "role": "contributor"}),
    )
    .await;
    ensure!(
        r.status() == StatusCode::CREATED,
        "add member failed: {}",
        r.text().await?
    );
    Ok(())
}

async fn hosted_device(server: &Server, tok: &str, dev: u8) -> Result<()> {
    let r = server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", URL_SAFE_NO_PAD.encode([dev; 32]))
        .bearer_auth(tok)
        .json(&json!({"method": "hosted"}))
        .send()
        .await?;
    ensure!(
        r.status().is_success(),
        "hosted session failed: {} {}",
        r.status(),
        r.text().await?
    );
    Ok(())
}

async fn set_zone(server: &Server, bearer: &str, zone: &str) -> Result<()> {
    let r = server
        .internal(Method::PATCH, "/v1/me/profile", "127.0.0.1")
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .bearer_auth(bearer)
        .json(&json!({"time_zone": zone}))
        .send()
        .await?;
    ensure!(
        r.status() == StatusCode::OK,
        "patch profile failed: {}",
        r.text().await?
    );
    Ok(())
}

async fn unread_count(server: &Server, bearer: &str, ns: &str) -> Result<u64> {
    let path = format!("/v1/namespaces/{ns}/inbox/counts");
    let r = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await?;
    ensure!(
        r.status() == StatusCode::OK,
        "inbox counts status {}",
        r.status()
    );
    r.json::<Value>().await?["unread"]
        .as_u64()
        .context("missing unread count")
}

async fn wait_for_unread(server: &Server, bearer: &str, ns: &str, expected: u64) -> Result<()> {
    timeout(TEST_TIMEOUT, async {
        while unread_count(server, bearer, ns).await? != expected {
            sleep(POLL).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await?
}

async fn wait_for_space_notifs(
    server: &Server,
    acc: Uuid,
    space: Uuid,
    expected: usize,
) -> Result<()> {
    timeout(TEST_TIMEOUT, async {
        loop {
            let db = server.open_database().await;
            let n = count_rows(&db, "notification", Some(acc), None, Some(space)).await?;
            db.close().await?;
            if n == expected {
                return Ok::<_, anyhow::Error>(());
            }
            sleep(POLL).await;
        }
    })
    .await?
}

async fn wait_digest_due(server: &Server, account_id: Uuid) -> Result<()> {
    let q = Query::select()
        .column(Alias::new("next_slot_at"))
        .from(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account_id))
        .to_owned();
    let db = server.open_database().await;
    let slot: DateTime<Utc> = db
        .query_one(&q)
        .await?
        .context("missing digest_setting")?
        .try_get_by_index::<Option<_>>(0)?
        .context("missing next_slot_at")?;
    db.close().await?;
    if let Ok(wait) = (slot - Utc::now()).to_std() {
        sleep(wait + Duration::from_millis(100)).await;
    }
    Ok(())
}

async fn wait_for_mail(stub: &MailStub, start: usize, domain: &str, to: &str) -> Result<()> {
    let pred = |m: &RecordedMail| m.domain == domain && m.to.as_deref() == Some(to);
    timeout(TEST_TIMEOUT, async {
        while !stub.messages().iter().skip(start).any(pred) {
            sleep(POLL).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await?
}

async fn count_rows(
    db: &DatabaseConnection,
    table: &str,
    acc: Option<Uuid>,
    ten: Option<Uuid>,
    sp: Option<Uuid>,
) -> Result<usize> {
    let mut q = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new(table))
        .to_owned();
    if let Some(a) = acc {
        q.and_where(Expr::col(Alias::new("account_id")).eq(a));
    }
    if let Some(t) = ten {
        q.and_where(Expr::col(Alias::new("tenant_id")).eq(t));
    }
    if let Some(s) = sp {
        q.and_where(Expr::col(Alias::new("space_id")).eq(s));
    }
    Ok(db.query_all(&q).await?.len())
}

async fn team_tenant_id(db: &DatabaseConnection) -> Result<Uuid> {
    let q = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("space_tenant"))
        .and_where(Expr::col(Alias::new("slug")).eq("team"))
        .to_owned();
    Ok(db
        .query_one(&q)
        .await?
        .context("missing team tenant")?
        .try_get_by_index(0)?)
}

async fn erase_space(dir: &Directory, tid: Uuid, sid: Uuid) -> Result<()> {
    let fallback = format!(
        "sqlite:{}",
        dir.path().join("data/lorebay.sqlite3").display()
    );
    let url = dir.database_url().unwrap_or(fallback);
    let db = Database::connect(&DatabaseOptions::from_url(url.into())?).await?;
    let funcs = [
        storage_purge_functions(),
        notification_purge_functions(Arc::new(NoopBus)),
    ]
    .concat();
    let reg = ErasureRegistry::new(funcs, Vec::new())?;
    let scope = Scope::builder().kind(ScopeKind::Space).id(sid).build();
    let er = Erasure::builder()
        .scope(scope)
        .tenant_id(Some(tid))
        .space_id(Some(sid))
        .cause(ErasureCause::Deletion)
        .class(PurgeClass::Hour)
        .build();
    let tx = db.begin_write().await?;
    erase(&tx, &reg, &[er], &ErasureParts::new()).await?;
    db.commit_write(tx).await?;
    db.connection().clone().close().await?;
    Ok(())
}

async fn delete_digest_setting(dir: &Directory, acc: Uuid) -> Result<()> {
    let db = dir.open_database().await;
    let mut q = Query::delete();
    q.from_table(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(acc));
    db.execute(&q).await?;
    db.close().await?;
    Ok(())
}

async fn assert_one_digest_per_period(db: &DatabaseConnection, acc: Uuid) -> Result<()> {
    let mut q = Query::select();
    q.columns(["tenant_id", "digest_period_started_at"].map(Alias::new))
        .from(Alias::new("notification_delivery"))
        .and_where(Expr::col(Alias::new("recipient_id")).eq(acc))
        .and_where(Expr::col(Alias::new("purpose")).eq("digest"));
    let mut seen = HashSet::new();
    for row in db.query_all(&q).await? {
        let t: Option<Uuid> = row.try_get_by_index(0)?;
        let p: DateTime<Utc> = row
            .try_get_by_index::<Option<_>>(1)?
            .context("missing period")?;
        ensure!(
            seen.insert((t, p)),
            "duplicate digest intent for {t:?} in period {p}"
        );
    }
    ensure!(!seen.is_empty(), "expected at least one digest period");
    Ok(())
}

async fn assert_berlin_slot(db: &DatabaseConnection, acc: Uuid) -> Result<()> {
    let mut q = Query::select();
    q.columns(["frequency", "hour", "next_slot_at"].map(Alias::new))
        .from(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(acc));
    let row = db
        .query_one(&q)
        .await?
        .context("deleted digest_setting was not recreated")?;
    assert_eq!(
        (
            row.try_get_by_index::<String>(0)?.as_str(),
            row.try_get_by_index::<i16>(1)?
        ),
        ("daily", 8)
    );
    let slot: DateTime<Utc> = row
        .try_get_by_index::<Option<_>>(2)?
        .context("missing next_slot_at")?;
    let ts = Timestamp::from_microsecond(slot.timestamp_micros())?;
    let z = ts.to_zoned_datetime(TimeZone::get("Europe/Berlin")?);
    assert_eq!((z.hour(), z.minute(), z.second()), (8, 0, 0));
    Ok(())
}
