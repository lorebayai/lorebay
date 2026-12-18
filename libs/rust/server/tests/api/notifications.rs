use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use axum::extract::FromRef;
use chrono::Utc;
use lorebay_auth::{AccountInbound, AuthState, OutsideAccount, SignUpMode};
use lorebay_core::Event;
use lorebay_database::Database;
use lorebay_jobs::ProcessRole;
use lorebay_notifications::{
    Action, EmailRule, Fields, HostKind, InboxQuery, InboxUpdate, KindGroup, NotificationClass,
    NotificationType, NotifierAdapter, RenderContext, RenderedText, TypeHandler, UpdateKind,
    list_deliveries, list_inbox, notification_instances,
};
use lorebay_server::{AppState, Server, ServerBuilder};
use lorebay_testkit::MailStub;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use serde_json::json;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{Fixture, browser_session, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};

const POLL: Duration = Duration::from_millis(25);
const BUDGET: Duration = Duration::from_secs(15);

#[derive(Debug)]
struct HostMilestoneHandler;

impl TypeHandler for HostMilestoneHandler {
    fn fields(&self, e: &Event) -> Option<Fields> {
        Some(Fields(BTreeMap::from([
            ("tenant_id".into(), json!(e.tenant_id?)),
            ("milestone".into(), json!("alpha")),
        ])))
    }

    fn render(&self, fields: &Fields, _: &RenderContext) -> Option<RenderedText> {
        let m = fields.0.get("milestone")?.as_str()?;
        Some(
            RenderedText::builder()
                .subject(format!("Milestone {m}"))
                .lines(vec![format!("Reached {m}.")])
                .action(None::<Action>)
                .build(),
        )
    }
}

#[tokio::test]
async fn host_notification_type_fills_the_inbox() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    cfg.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let host_kind = HostKind {
        key: "acme.milestone".into(),
        label: "Milestones".into(),
        group: KindGroup::Goals,
    };
    let milestone = NotificationType::builder()
        .key("acme.milestone")
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Host(host_kind)))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([(
            "acme.milestone_reached".into(),
            vec![1_i16],
        )]))
        .handler(Arc::new(HostMilestoneHandler))
        .build();
    let (builder, recv) = capture_auth(users_file_builder(cfg).notification_types(vec![milestone]));
    let (serving, (_, internal, _)) = serve(builder).await;
    let auth = recv.recv()?;
    let org = Uuid::parse_str(auth.org_tenant.get().context("missing org")?)?;
    let _alice = browser_session(internal, "alice").await;
    let (account, person) = org_person(&auth.database, org).await?;

    let ev = Event::builder()
        .id(Uuid::now_v7())
        .kind("acme.milestone_reached")
        .schema_version(1_i16)
        .operation("HostMilestone")
        .occurred_at(Utc::now())
        .tenant_id(Some(org))
        .recipients(vec![person])
        .build();
    let tx = auth.database.begin_write().await?;
    auth.library.events().append(&tx, &[ev]).await?;
    auth.library.finish_write(tx, &[], None).await?;

    let conn = auth.database.connection();
    let update = wait_for_inbox_type(conn, account, org, "acme.milestone").await?;
    assert_eq!(update.kind.as_deref(), Some("acme.milestone"));
    assert!(list_deliveries(conn, account).await?.is_empty());

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn account_inbound_email_changes_send_each_replaced_address_once() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    fixture.config.identity.sign_up = SignUpMode::Open;
    let account = seed_email_changes_before_intake(&fixture).await?;

    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    cfg.notifier.adapter = NotifierAdapter::Mailgun;
    cfg.notifier.security_from = Some("security@sec.example.com".into());
    cfg.notifier.security_key = Some(Secret::from("sec-key".to_owned()));
    cfg.notifier.mailgun_api_url = Some(stub.base_url()?);

    let (builder, recv) = capture_auth(Server::builder(cfg.clone()));
    let (serving, _) = serve(builder).await;
    let auth = recv.recv()?;
    let mails = stub.wait_for_messages(2, BUDGET).await?;
    let recipients: BTreeSet<_> = mails.iter().filter_map(|m| m.to.as_deref()).collect();
    assert_eq!(
        recipients,
        BTreeSet::from(["alice-a@example.com", "alice-b@example.com"])
    );
    assert!(mails.iter().all(|m| m.domain == "sec.example.com"));
    let conn = auth.database.connection();
    assert_eq!(list_deliveries(conn, account).await?.len(), 2);

    let before_seq = wait_for_consumer_seq(conn, 1).await?;
    serving.abort();
    let _ = serving.await;
    reset_consumer_position(conn).await?;
    drop(auth);

    let (retry_builder, retry_recv) = capture_auth(Server::builder(cfg));
    let (retry_serving, _) = serve(retry_builder).await;
    let retry_auth = retry_recv.recv()?;
    let retry_conn = retry_auth.database.connection();
    wait_for_consumer_seq(retry_conn, before_seq).await?;
    sleep(Duration::from_millis(300)).await;
    assert_eq!(stub.messages().len(), 2);
    assert_eq!(list_deliveries(retry_conn, account).await?.len(), 2);

    retry_serving.abort();
    let _ = retry_serving.await;
    fixture.close().await;
    Ok(())
}

fn capture_auth(builder: ServerBuilder) -> (ServerBuilder, Receiver<AuthState>) {
    let (send, recv) = channel();
    let cap = Arc::new(Mutex::new(Some(send)));
    let b = builder.initialize(move |app: &AppState| {
        if let Some(tx) = cap.lock().unwrap().take() {
            let _ = tx.send(AuthState::from_ref(app));
        }
        Ok(())
    });
    (b, recv)
}

async fn org_person(db: &Database, org: Uuid) -> Result<(Uuid, Uuid)> {
    let q = Query::select()
        .columns(["account_id", "person_id"].map(Alias::new))
        .from(Alias::new("account_person"))
        .and_where(Expr::col(Alias::new("tenant_id")).eq(org))
        .to_owned();
    let row = db
        .connection()
        .query_one(&q)
        .await?
        .context("missing account_person row")?;
    Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?))
}

async fn seed_email_changes_before_intake(fixture: &Fixture) -> Result<Uuid> {
    let (builder, recv) = capture_auth(Server::builder(fixture.config.clone()));
    let router = builder.build().await?;
    let auth = recv.recv()?;
    let inbound = AccountInbound::new(auth.clone());
    let outside = OutsideAccount::builder()
        .issuer("https://id.example.com")
        .subject("alice-email-history")
        .email(Some("alice-a@example.com".into()))
        .email_verified(true)
        .build();
    let account = inbound.ensure_account(outside).await?;
    inbound
        .change_account_email(account, "alice-b@example.com", Utc::now())
        .await?;
    inbound
        .change_account_email(account, "alice-c@example.com", Utc::now())
        .await?;
    let conn = auth.database.connection();
    ensure!(
        list_deliveries(conn, account).await?.is_empty(),
        "build() must not start intake jobs"
    );
    drop(router);
    conn.clone().close().await?;
    Ok(account)
}

async fn wait_for_inbox_type(
    conn: &DatabaseConnection,
    account_id: Uuid,
    tenant_id: Uuid,
    type_key: &str,
) -> Result<InboxUpdate> {
    let query = InboxQuery::builder()
        .account_id(account_id)
        .tenant_id(tenant_id)
        .limit(20_u64)
        .build();
    timeout(BUDGET, async {
        loop {
            let items = list_inbox(conn, &query).await?;
            if let Some(found) = items.into_iter().find(|u| u.type_key == type_key) {
                return Ok::<_, anyhow::Error>(found);
            }
            sleep(POLL).await;
        }
    })
    .await?
}

async fn consumer_names(conn: &DatabaseConnection) -> Result<Vec<String>> {
    Ok(notification_instances(conn)
        .await?
        .into_iter()
        .map(|i| i.consumer())
        .collect())
}

async fn reset_consumer_position(conn: &DatabaseConnection) -> Result<()> {
    let cols = [
        "position_xid",
        "position_seq",
        "published_xid",
        "published_seq",
    ];
    let q = Query::update()
        .table(Alias::new("consumer_position"))
        .values(cols.map(|c| (Alias::new(c), 0_i64.into())))
        .and_where(Expr::col(Alias::new("consumer")).is_in(consumer_names(conn).await?))
        .to_owned();
    conn.execute(&q).await?;
    Ok(())
}

async fn wait_for_consumer_seq(conn: &DatabaseConnection, min_seq: i64) -> Result<i64> {
    let names = consumer_names(conn).await?;
    timeout(BUDGET, async {
        loop {
            let q = Query::select()
                .column(Alias::new("position_seq"))
                .from(Alias::new("consumer_position"))
                .and_where(Expr::col(Alias::new("consumer")).is_in(names.clone()))
                .to_owned();
            let seqs: Vec<i64> = conn
                .query_all(&q)
                .await?
                .into_iter()
                .filter_map(|r| r.try_get_by_index(0).ok())
                .collect();
            if let Some(seq) = seqs
                .iter()
                .copied()
                .min()
                .filter(|_| !seqs.is_empty())
                .filter(|&s| s >= min_seq)
            {
                return Ok::<_, anyhow::Error>(seq);
            }
            sleep(POLL).await;
        }
    })
    .await?
}
