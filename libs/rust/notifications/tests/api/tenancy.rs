use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, HOME_SURFACE, LogHandler};
use lorebay_database::Database;
use lorebay_live::InProcessLiveBus;
use lorebay_messages::Message;
use lorebay_notifications::{
    Action, CurrentNotification, DEFAULT_DIGEST_TIMER, DIGEST_TYPE_KEY, DeliveryState, EmailClass,
    EmailPace, EmailRule, Fields, Link, NotificationClass, NotificationFacts, NotificationReader,
    RecipientDirectory, RenderedEmail, RenderedText, RowPlace, TypeRegistry, UpdateKind,
    core_types, list_deliveries, list_inbox, with_moment_facts,
};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, ExecResult, SqlErr, StatementBuilder};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::{TEST_ADDRESS, delivery_when, email_consumer, queue_mail};
use crate::digest::{add_member, run_digest, seed_schedule};
use crate::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, append_with_facts, in_english, moment, named,
    render_context, run_worker, seed_directory, seed_tenant_people, with_database, without_bdi,
    worded, worker_settings,
};
use crate::inbox::inbox_query;
use crate::pipeline::{Directory, commit_part, fan_out};
use crate::unsubscribe::keys;

const ACCOUNT: Uuid = Uuid::from_u128(1);
const DELETED_AT: &str = "2026-12-04T06:00:00Z";
const DELETION: &str = "Cartography was deleted by Sam";
const DIGEST_AT: &str = "2026-12-04T07:00:00Z";
const ORG_DELETED: &str = "tenancy.org_deleted";

#[test]
fn core_catalog_registers_tenancy_moments() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let access_email = EmailRule::Always {
        footer:
            "Lorebay always sends emails about changes to your access. You can't turn them off."
                .into(),
        listed: Some("changes to your access".into()),
        pace: EmailPace::AtOnce,
    };
    for (kind, key, class, row, email) in [
        (
            "person.added",
            "tenancy.added_to_org",
            NotificationClass::Activity { category: None },
            RowPlace::EventScope,
            EmailRule::Never,
        ),
        (
            "person.removed",
            "tenancy.removed_from_org",
            NotificationClass::Transactional,
            RowPlace::PersonalNamespace,
            access_email.clone(),
        ),
        (
            "tenant.deleted",
            "tenancy.org_deleted",
            NotificationClass::Transactional,
            RowPlace::PersonalNamespace,
            access_email,
        ),
    ] {
        let notice = registry
            .types_for(kind, 1)
            .with_context(|| format!("No type claims {kind} [1]"))?;
        assert_eq!(registry.versions(kind), Some([1].as_slice()));
        assert_eq!(notice.key, key);
        assert_eq!(notice.class, class);
        assert_eq!(notice.update_kind, Some(UpdateKind::Org));
        assert_eq!(worded(&notice.email), email);
        assert_eq!(
            notice.row, row,
            "Access losses need a home that survives the reader's access to the org"
        );
    }
    Ok(())
}

#[tokio::test]
async fn removal_queues_mail_only_when_someone_else_removes_person() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new(DELETED_AT.parse()?));
        let (template, mut directory) = fan_out(1)?;
        let actor = Some(Uuid::now_v7());
        let tenant = template.tenant_id.context("missing org")?;
        let mut left = tenancy_moment(
            "person.removed",
            "RemovePerson",
            tenant,
            actor,
            json!({"left": true}),
        )?;
        left.recipients = template.recipients.clone();
        let mut removed = left.clone();
        removed.id = Uuid::now_v7();
        removed.metadata.insert("left".into(), json!(false));
        directory
            .personal
            .insert(ACCOUNT, (Uuid::now_v7(), Uuid::now_v7()));
        directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(ACCOUNT, "Europe/Berlin".into());
        seed_directory(db, Some(tenant), &directory).await?;

        queue_mail(
            db,
            core_types(),
            &directory,
            &clock,
            &[left, removed.clone()],
        )
        .await?;

        let queued = list_deliveries(db.database.connection(), ACCOUNT).await?;
        let keys: Vec<_> = queued.into_iter().map(|row| row.source_key).collect();
        assert_eq!(
            keys,
            [format!("event:{}", removed.id)],
            "a leave is the reader's own act"
        );
        Ok(())
    })
    .await
}

#[test]
fn added_notice_is_raised_only_when_someone_else_adds_person() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let (tenant, sam) = (Uuid::now_v7(), Uuid::now_v7());
    let mut event = tenancy_moment("person.added", "AddPerson", tenant, Some(sam), json!({}))?;
    let notice = registry
        .types_for(&event.kind, 1)
        .context("No type claims person.added [1]")?;
    let fields = notice.handler.fields(&event).context("Sam added someone")?;
    let mut context = render_context()?;
    context.names = BTreeMap::from([(tenant, named("Acme")), (sam, named("Sam"))]);
    let text = registry
        .render(&notice.key, &fields, &context)
        .context("the addition renders")?;
    assert_eq!(text.subject, "You were added to Acme by Sam");
    assert_eq!(
        text.action
            .and_then(|action| action.link)
            .map(|link| link.url.to_string()),
        Some(format!("https://lorebay.example.com/{tenant}"))
    );

    event.recipients = vec![sam];
    assert_eq!(notice.handler.fields(&event), None, "Sam added Sam");
    event.actor = None;
    assert_eq!(notice.handler.fields(&event), None, "nobody added them");
    Ok(())
}

#[test]
fn tenancy_removal_renders_when_names_disappear() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let tenant = Uuid::now_v7();
    let actor = Uuid::now_v7();
    let event = tenancy_moment(
        "person.removed",
        "RemovePerson",
        tenant,
        Some(actor),
        json!({}),
    )?;
    let notice = registry
        .types_for(&event.kind, 1)
        .context("No type claims person.removed [1]")?;
    let fields = notice.handler.fields(&event).unwrap();
    assert_eq!(fields.0.get("left"), Some(&json!(false)));

    let mut context = render_context()?;
    context.names.insert(actor, named("Sam"));
    assert_eq!(
        registry
            .render(&notice.key, &fields, &context)
            .map(in_english),
        Some(text("You were removed from an org you were in by Sam"))
    );
    context.names.clear();
    context.names.insert(tenant, named("Cartography"));
    assert_eq!(
        registry
            .render(&notice.key, &fields, &context)
            .map(in_english),
        Some(text("You were removed from Cartography by someone"))
    );
    Ok(())
}

#[test]
fn org_deletion_renders_when_unattributed() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let tenant = Uuid::now_v7();
    let event = tenancy_moment("tenant.deleted", "DeleteTenant", tenant, None, json!({}))?;
    let notice = registry
        .types_for(&event.kind, 1)
        .context("No type claims tenant.deleted [1]")?;
    let fields = notice.handler.fields(&event).unwrap();
    assert_eq!(
        fields,
        Fields(BTreeMap::from([
            ("tenant_id".into(), json!(tenant)),
            ("actor_person_id".into(), Value::Null),
        ]))
    );
    assert_eq!(
        registry
            .render(&notice.key, &fields, &render_context()?)
            .map(in_english),
        Some(text("an org you were in was deleted by someone"))
    );
    Ok(())
}

#[tokio::test]
async fn org_deletion_renders_from_kept_facts() -> Result<()> {
    with_database(async |db| {
        let personal = (Uuid::now_v7(), Uuid::now_v7());
        let clock = Arc::new(TestClock::new(DELETED_AT.parse()?));
        let (event, names, mut directory) = deleted_org(db, personal)?;
        let removal = other_news(&event, &mut directory)?;
        seed_directory(db, event.tenant_id, &directory).await?;
        let timer = DEFAULT_DIGEST_TIMER;
        seed_schedule(db, &clock, ACCOUNT, (8, "Europe/Berlin"), timer).await?;
        let events = append_with_facts(&db.database, &event, &names).await?;
        let producer = email_consumer(
            core_types(),
            directory.clone(),
            Arc::new(InProcessLiveBus::new(100)),
            clock.clone(),
            vec![EmailClass::Activity, EmailClass::Transactional],
        )?;
        let read = producer.read(&db.database, &events).await?;
        commit_part(&db.database, &producer, &events[0], &read, None).await?;
        let ids: Vec<_> = names.keys().copied().collect();
        assert_eq!(
            inbox_lines(db, &directory, personal, &ids).await?,
            [DELETION],
            "the Inbox names the deleted org and its deleter from the moment's kept names"
        );

        let emails = delivered(db, directory.clone(), clock.clone(), ORG_DELETED).await?;
        let notice = emails
            .first()
            .context("the deletion always sends its email")?;
        assert_eq!(
            notice.subject, DELETION,
            "the deletion's email names the org and its deleter from the moment's kept names"
        );
        assert!(
            notice.text.contains(DELETION) && without_bdi(&notice.html).contains(DELETION),
            "the deletion's email body carries the same line as its subject"
        );
        let events = append_with_facts(&db.database, &removal, &names).await?;
        let read = producer.read(&db.database, &events).await?;
        commit_part(&db.database, &producer, &events[0], &read, None).await?;
        clock.set(DIGEST_AT.parse()?);
        run_digest(db, &directory, &clock, timer, (ACCOUNT, 1)).await?;
        assert_removal_digest(&delivered(db, directory, clock, DIGEST_TYPE_KEY).await?)?;
        Ok(())
    })
    .await
}

/// A leave, which is never mailed: the deletion's own email keeps the deletion out of the digest.
fn other_news(deletion: &Event, directory: &mut Directory) -> Result<Event> {
    let mut removal = tenancy_moment(
        "person.removed",
        "RemovePerson",
        deletion.tenant_id.context("missing org")?,
        deletion.actor.as_ref().map(|actor| actor.person_id),
        json!({"left": true}),
    )?;
    removal.recipients = deletion.recipients.clone();
    removal.occurred_at = deletion.occurred_at;
    let gone = CurrentNotification::Ready(NotificationFacts::default());
    directory
        .current
        .insert((ACCOUNT, removal.id), gone.clone());
    directory.current_digest.insert((ACCOUNT, removal.id), gone);
    Ok(removal)
}

#[test]
fn org_removal_names_each_canceled_task_space() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let (tenant, actor, design, ops) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut context = render_context()?;
    context.names = BTreeMap::from([
        (tenant, named("Cartography")),
        (actor, named("Sam")),
        (design, named("Design")),
        (ops, named("Ops")),
    ]);
    let notice = registry
        .types_for("person.removed", 1)
        .context("No type claims person.removed [1]")?;
    let event = tenancy_moment(
        "person.removed",
        "RemovePerson",
        tenant,
        Some(actor),
        json!({
            "left": false,
            "canceled_tasks": ["T-1", "T-1"],
            "canceled_task_spaces": [
                {"space_id": design, "key": "T-1"},
                {"space_id": ops, "key": "T-1"},
            ],
        }),
    )?;
    let fields = notice.handler.fields(&event).context("missing fields")?;
    let rendered = registry
        .render(&notice.key, &fields, &context)
        .map(|text| in_english(text).lines);
    assert_eq!(
        rendered,
        Some(vec![Message::from(
            "You were removed from Cartography by Sam · your agents' T-1 in Design and T-1 in Ops canceled"
        ),])
    );
    let email = notice
        .handler
        .email_text(&fields, &context)
        .map(|text| in_english(text).lines);
    assert_eq!(
        email,
        Some(vec![Message::from(
            "Your agents' tasks T-1 in Design and T-1 in Ops were canceled."
        ),])
    );
    Ok(())
}

#[test]
fn org_leave_falls_back_when_canceled_task_space_is_missing() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let (tenant, actor, gone) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let mut context = render_context()?;
    context.names = BTreeMap::from([(tenant, named("Cartography")), (actor, named("Sam"))]);
    let notice = registry
        .types_for("person.removed", 1)
        .context("No type claims person.removed [1]")?;
    let deleted = tenancy_moment(
        "person.removed",
        "RemovePerson",
        tenant,
        Some(actor),
        json!({
            "left": true,
            "canceled_tasks": ["T-1"],
            "canceled_task_spaces": [{"space_id": gone, "key": "T-1"}],
        }),
    )?;
    let fields = notice.handler.fields(&deleted).context("missing fields")?;
    assert_eq!(
        registry
            .render(&notice.key, &fields, &context)
            .map(|text| in_english(text).lines),
        Some(vec![Message::from(
            "You left Cartography · your agent's T-1 in a space you were in canceled"
        ),])
    );
    Ok(())
}

#[test]
fn org_deletion_button_names_home_where_home_is_released() -> Result<()> {
    let registry = TypeRegistry::new(core_types())?;
    let tenant = Uuid::now_v7();
    let event = tenancy_moment("tenant.deleted", "DeleteTenant", tenant, None, json!({}))?;
    let notice = registry
        .types_for(&event.kind, 1)
        .context("No type claims tenant.deleted [1]")?;
    let fields = notice.handler.fields(&event).context("missing fields")?;
    let mut context = render_context()?;
    context.released = Arc::new(|surface| surface == HOME_SURFACE);

    let rendered = registry.render(&notice.key, &fields, &context);

    let button = rendered.and_then(|text| text.action?.link);
    assert_eq!(
        button.map(|link| link.label.english()),
        Some("Open Home".into())
    );
    Ok(())
}

fn assert_removal_digest(emails: &[RenderedEmail]) -> Result<()> {
    let digest = emails
        .iter()
        .find(|email| email.class == EmailClass::Activity)
        .context("the Personal namespace's digest was sent")?;
    for (part, home) in [
        (&digest.text, "https://lorebay.example.com/team/\n"),
        (&digest.html, "href=\"https://lorebay.example.com/team/\""),
    ] {
        let part = without_bdi(part);
        assert!(
            part.contains("You left Cartography"),
            "a digest page renders the unread departure from the moment's kept names"
        );
        assert!(!part.contains(DELETION), "the deletion was already mailed");
        assert!(
            part.contains("new for you · Dec 4") && part.contains(home),
            "a Personal digest is for the reader, and a deleted org links their Home"
        );
    }
    assert_eq!(digest.subject, "For you: 1 update · Dec 4");
    assert!(digest.html.contains("src=\"cid:lorebay-logo.png\""));
    assert_eq!(digest.inline_images.len(), 1);
    Ok(())
}

fn deleted_org(
    db: &TestDatabase,
    personal: (Uuid, Uuid),
) -> Result<(Event, BTreeMap<Uuid, String>, Directory)> {
    let (template, mut directory) = fan_out(1)?;
    let tenant = template.tenant_id.context("missing org")?;
    let actor = Uuid::now_v7();
    let mut event = tenancy_moment(
        "tenant.deleted",
        "DeleteTenant",
        tenant,
        Some(actor),
        json!({}),
    )?;
    event.recipients = template.recipients;
    event.occurred_at = DELETED_AT.parse()?;
    directory.personal.insert(ACCOUNT, personal);
    add_member(
        &mut directory,
        ACCOUNT,
        personal.0,
        personal.1,
        "Europe/Berlin",
    );
    directory.addresses.insert(ACCOUNT, TEST_ADDRESS.into());
    let gone = CurrentNotification::Ready(NotificationFacts::default());
    directory.current.insert((ACCOUNT, event.id), gone.clone());
    directory.current_digest.insert((ACCOUNT, event.id), gone);
    let namespace = NotificationFacts::builder()
        .names(BTreeMap::from([(personal.0, named("Lark"))]))
        .build();
    directory
        .digest_scopes
        .insert((ACCOUNT, personal.0), CurrentNotification::Ready(namespace));
    directory.database = Some(db.database.clone());
    let names = BTreeMap::from([(tenant, "Cartography".into()), (actor, "Sam".into())]);
    Ok((event, names, directory))
}

async fn inbox_lines(
    db: &TestDatabase,
    directory: &Directory,
    (tenant, person): (Uuid, Uuid),
    ids: &[Uuid],
) -> Result<Vec<String>> {
    let rows = list_inbox(db.database.connection(), &inbox_query(ACCOUNT, tenant, 10)).await?;
    let [row] = rows.as_slice() else {
        anyhow::bail!("the deletion raises one update in the Personal namespace");
    };
    let reader = NotificationReader::builder()
        .account_id(ACCOUNT)
        .tenant_id(Some(tenant))
        .person_id(Some(person))
        .build();
    let kept = directory.moment_facts(&reader, &[row.event_id]).await?;
    let mut context = render_context()?;
    context.names = with_moment_facts(
        &row.type_key,
        directory.names(ids).await?,
        kept.get(&row.event_id),
    );
    let rendered = TypeRegistry::new(core_types())?
        .render(&row.type_key, &row.fields, &context)
        .context("missing deletion renderer")?;
    Ok(rendered.lines.iter().map(Message::english).collect())
}

async fn delivered(
    db: &TestDatabase,
    directory: Directory,
    clock: Arc<TestClock>,
    key: &str,
) -> Result<Vec<RenderedEmail>> {
    let notifier = Arc::new(CapturingNotifier::default());
    let settings = worker_settings(directory, clock, notifier.clone(), Some(keys()?))?;
    let jobs = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
    let row = delivery_when(db, ACCOUNT, |row| {
        row.type_key == key && (row.state != DeliveryState::Pending || row.reason.is_some())
    })
    .await;
    jobs.stop().await;
    let row = row?;
    assert_eq!(
        (row.state, row.reason),
        (DeliveryState::Sent, None),
        "the deletion's email and the digest render without current names"
    );
    Ok(notifier.emails())
}

fn tenancy_moment(
    kind: &str,
    operation: &str,
    tenant: Uuid,
    actor: Option<Uuid>,
    metadata: Value,
) -> Result<Event> {
    let mut event = moment(kind, operation, serde_json::from_value(metadata)?)?;
    event.tenant_id = Some(tenant);
    event.actor = actor.map(|person_id| {
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(person_id)
            .channel(ActorChannel::Web)
            .build()
    });
    event.recipients = vec![Uuid::now_v7()];
    Ok(event)
}

fn text(words: &str) -> RenderedText {
    let home = Url::parse("https://lorebay.example.com/")
        .ok()
        .map(|url| Link::builder().label("Open Inbox").url(url).build());
    RenderedText {
        subject: words.into(),
        preheader: None,
        lines: vec![words.into()],
        action: Some(Action::builder().link(home).build()),
    }
}

#[derive(DeriveIden)]
enum Notification {
    AccountId,
    AgentId,
    Code,
    CreatedAt,
    EventId,
    Fields,
    Generation,
    Id,
    Kind,
    ObjectRefs,
    OccurredAt,
    OutermostId,
    PersonId,
    RecordId,
    SpaceId,
    Table,
    TenantId,
    TypeKey,
}

#[derive(DeriveIden)]
enum NotificationBatchWindow {
    AccountId,
    AgentId,
    Count,
    EventId,
    HourStartedAt,
    Id,
    PersonId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum NotificationDelivery {
    Address,
    AgentId,
    Attempts,
    BatchStartedAt,
    Class,
    CreatedAt,
    DigestPeriodStartedAt,
    DigestWindowStartedAt,
    DueAt,
    EventId,
    EventKind,
    EventSchemaVersion,
    ExpiresAt,
    Fields,
    Id,
    KeptUntil,
    Lane,
    NextAttemptAt,
    ObjectRefs,
    OutermostId,
    PersonId,
    ProviderMessage,
    ProviderStatus,
    Purpose,
    Reason,
    RecipientId,
    RecipientKind,
    RecordId,
    SlotAt,
    SourceKey,
    SpaceId,
    State,
    Table,
    TenantId,
    TypeKey,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum NotificationRelayItem {
    AccountId,
    DecidedAt,
    DeliveryId,
    EventId,
    Held,
    Id,
    KeptUntil,
    PersonId,
    RecordId,
    Table,
    TenantId,
}

struct NotificationTenants {
    now: DateTime<FixedOffset>,
    person_a: Uuid,
    person_b: Uuid,
    tenant_a: Uuid,
    tenant_b: Uuid,
}

#[tokio::test]
async fn notification_composite_foreign_keys_refuse_cross_tenant_links() -> Result<()> {
    with_database(async |db| {
        let ctx = NotificationTenants {
            now: AT.parse()?,
            person_a: Uuid::now_v7(),
            person_b: Uuid::now_v7(),
            tenant_a: Uuid::now_v7(),
            tenant_b: Uuid::now_v7(),
        };
        seed_tenant_people(db, ctx.tenant_a, &[ctx.person_a]).await?;
        seed_tenant_people(db, ctx.tenant_b, &[ctx.person_b]).await?;
        let database = &db.database;

        verify_batch_window_fks(database, &ctx).await?;
        verify_relay_item_fks(database, &ctx).await?;
        verify_notification_fks(database, &ctx).await?;
        verify_delivery_fks(database, &ctx).await?;
        Ok(())
    })
    .await
}

async fn verify_batch_window_fks(db: &Database, ctx: &NotificationTenants) -> Result<()> {
    assert_fk_error(
        insert_batch_window(db, Uuid::now_v7(), ctx.tenant_a, ctx.person_b, ctx.now).await,
        "notification_batch_window cross-tenant insert",
    );
    let valid_id = Uuid::now_v7();
    insert_batch_window(db, valid_id, ctx.tenant_a, ctx.person_a, ctx.now).await?;
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationBatchWindow::Table)
                .value(NotificationBatchWindow::PersonId, ctx.person_b)
                .and_where(Expr::col(NotificationBatchWindow::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_batch_window cross-tenant person_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationBatchWindow::Table)
                .value(NotificationBatchWindow::TenantId, ctx.tenant_b)
                .and_where(Expr::col(NotificationBatchWindow::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_batch_window cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_relay_item_fks(db: &Database, ctx: &NotificationTenants) -> Result<()> {
    assert_fk_error(
        insert_relay_item(db, Uuid::now_v7(), ctx.tenant_a, ctx.person_b, ctx.now).await,
        "notification_relay_item cross-tenant insert",
    );
    let valid_id = Uuid::now_v7();
    insert_relay_item(db, valid_id, ctx.tenant_a, ctx.person_a, ctx.now).await?;
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationRelayItem::Table)
                .value(NotificationRelayItem::PersonId, ctx.person_b)
                .and_where(Expr::col(NotificationRelayItem::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_relay_item cross-tenant person_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationRelayItem::Table)
                .value(NotificationRelayItem::TenantId, ctx.tenant_b)
                .and_where(Expr::col(NotificationRelayItem::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_relay_item cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_notification_fks(db: &Database, ctx: &NotificationTenants) -> Result<()> {
    assert_fk_error(
        insert_notification(
            db,
            Uuid::now_v7(),
            "cross01",
            (Some(ctx.tenant_a), Some(ctx.person_b)),
            ctx.now,
        )
        .await,
        "notification cross-tenant insert",
    );
    insert_notification(db, Uuid::now_v7(), "acct001", (None, None), ctx.now).await?;
    let valid_id = Uuid::now_v7();
    insert_notification(
        db,
        valid_id,
        "valid01",
        (Some(ctx.tenant_a), Some(ctx.person_a)),
        ctx.now,
    )
    .await?;
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(Notification::Table)
                .value(Notification::PersonId, ctx.person_b)
                .and_where(Expr::col(Notification::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification cross-tenant person_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(Notification::Table)
                .value(Notification::TenantId, ctx.tenant_b)
                .and_where(Expr::col(Notification::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification cross-tenant tenant_id update",
    );
    Ok(())
}

async fn verify_delivery_fks(db: &Database, ctx: &NotificationTenants) -> Result<()> {
    let missing_tenant = Uuid::now_v7();
    assert_fk_error(
        insert_delivery(
            db,
            Uuid::now_v7(),
            (Some(ctx.tenant_a), Some(ctx.person_b)),
            ctx.now,
        )
        .await,
        "notification_delivery cross-tenant insert",
    );
    assert_check_error(
        insert_delivery(db, Uuid::now_v7(), (None, Some(ctx.person_a)), ctx.now).await,
        "notification_delivery_person_id_tenant_id_check",
    );
    assert_fk_error(
        insert_delivery(db, Uuid::now_v7(), (Some(missing_tenant), None), ctx.now).await,
        "notification_delivery nonexistent tenant addressed insert",
    );
    insert_delivery(db, Uuid::now_v7(), (None, None), ctx.now).await?;
    let addressed_id = Uuid::now_v7();
    insert_delivery(db, addressed_id, (Some(ctx.tenant_a), None), ctx.now).await?;
    let valid_id = Uuid::now_v7();
    insert_delivery(
        db,
        valid_id,
        (Some(ctx.tenant_a), Some(ctx.person_a)),
        ctx.now,
    )
    .await?;
    verify_delivery_updates(db, valid_id, addressed_id, missing_tenant, ctx).await
}

async fn verify_delivery_updates(
    db: &Database,
    valid_id: Uuid,
    addressed_id: Uuid,
    missing_tenant: Uuid,
    ctx: &NotificationTenants,
) -> Result<()> {
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationDelivery::Table)
                .value(NotificationDelivery::PersonId, ctx.person_b)
                .and_where(Expr::col(NotificationDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_delivery cross-tenant person_id update",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationDelivery::Table)
                .value(NotificationDelivery::TenantId, ctx.tenant_b)
                .and_where(Expr::col(NotificationDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_delivery cross-tenant tenant_id update",
    );
    assert_check_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationDelivery::Table)
                .value(NotificationDelivery::TenantId, Option::<Uuid>::None)
                .and_where(Expr::col(NotificationDelivery::Id).eq(valid_id))
                .to_owned(),
        )
        .await,
        "notification_delivery_person_id_tenant_id_check",
    );
    assert_fk_error(
        exec_write(
            db,
            &Query::update()
                .table(NotificationDelivery::Table)
                .value(NotificationDelivery::TenantId, missing_tenant)
                .and_where(Expr::col(NotificationDelivery::Id).eq(addressed_id))
                .to_owned(),
        )
        .await,
        "notification_delivery nonexistent tenant addressed update",
    );
    Ok(())
}

async fn insert_batch_window(
    db: &Database,
    id: Uuid,
    tenant_id: Uuid,
    person_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(NotificationBatchWindow::Table)
            .columns([
                NotificationBatchWindow::Id,
                NotificationBatchWindow::PersonId,
                NotificationBatchWindow::AccountId,
                NotificationBatchWindow::TenantId,
                NotificationBatchWindow::AgentId,
                NotificationBatchWindow::HourStartedAt,
                NotificationBatchWindow::EventId,
                NotificationBatchWindow::Count,
            ])
            .values_panic([
                id.into(),
                person_id.into(),
                ACCOUNT.into(),
                tenant_id.into(),
                Uuid::now_v7().into(),
                now.into(),
                Option::<Uuid>::None.into(),
                1_i32.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_relay_item(
    db: &Database,
    id: Uuid,
    tenant_id: Uuid,
    person_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(NotificationRelayItem::Table)
            .columns([
                NotificationRelayItem::Id,
                NotificationRelayItem::PersonId,
                NotificationRelayItem::TenantId,
                NotificationRelayItem::AccountId,
                NotificationRelayItem::EventId,
                NotificationRelayItem::RecordId,
                NotificationRelayItem::DecidedAt,
                NotificationRelayItem::Held,
                NotificationRelayItem::DeliveryId,
                NotificationRelayItem::KeptUntil,
            ])
            .values_panic([
                id.into(),
                person_id.into(),
                tenant_id.into(),
                ACCOUNT.into(),
                Uuid::now_v7().into(),
                Option::<Uuid>::None.into(),
                now.into(),
                false.into(),
                Option::<Uuid>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn insert_notification(
    db: &Database,
    id: Uuid,
    code: &str,
    (tenant_id, person_id): (Option<Uuid>, Option<Uuid>),
    now: DateTime<FixedOffset>,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(Notification::Table)
            .columns([
                Notification::Id,
                Notification::Generation,
                Notification::Code,
                Notification::AccountId,
                Notification::TenantId,
                Notification::PersonId,
                Notification::EventId,
                Notification::OccurredAt,
                Notification::TypeKey,
                Notification::Kind,
                Notification::ObjectRefs,
                Notification::SpaceId,
                Notification::RecordId,
                Notification::OutermostId,
                Notification::AgentId,
                Notification::Fields,
                Notification::CreatedAt,
            ])
            .values_panic([
                id.into(),
                1_i32.into(),
                code.into(),
                ACCOUNT.into(),
                tenant_id.into(),
                person_id.into(),
                Uuid::now_v7().into(),
                now.into(),
                "test.notice".into(),
                Option::<String>::None.into(),
                json!([]).into(),
                Option::<Uuid>::None.into(),
                Option::<Uuid>::None.into(),
                Option::<Uuid>::None.into(),
                Option::<Uuid>::None.into(),
                json!({}).into(),
                now.into(),
            ])
            .to_owned(),
    )
    .await
}

fn delivery_columns() -> [NotificationDelivery; 35] {
    [
        NotificationDelivery::Id,
        NotificationDelivery::SourceKey,
        NotificationDelivery::EventId,
        NotificationDelivery::EventKind,
        NotificationDelivery::EventSchemaVersion,
        NotificationDelivery::SlotAt,
        NotificationDelivery::Purpose,
        NotificationDelivery::RecipientKind,
        NotificationDelivery::RecipientId,
        NotificationDelivery::TenantId,
        NotificationDelivery::PersonId,
        NotificationDelivery::Address,
        NotificationDelivery::TypeKey,
        NotificationDelivery::ObjectRefs,
        NotificationDelivery::SpaceId,
        NotificationDelivery::RecordId,
        NotificationDelivery::OutermostId,
        NotificationDelivery::AgentId,
        NotificationDelivery::BatchStartedAt,
        NotificationDelivery::DigestPeriodStartedAt,
        NotificationDelivery::DigestWindowStartedAt,
        NotificationDelivery::Fields,
        NotificationDelivery::Class,
        NotificationDelivery::Lane,
        NotificationDelivery::DueAt,
        NotificationDelivery::ExpiresAt,
        NotificationDelivery::State,
        NotificationDelivery::Attempts,
        NotificationDelivery::NextAttemptAt,
        NotificationDelivery::ProviderMessage,
        NotificationDelivery::Reason,
        NotificationDelivery::ProviderStatus,
        NotificationDelivery::KeptUntil,
        NotificationDelivery::CreatedAt,
        NotificationDelivery::UpdatedAt,
    ]
}

async fn insert_delivery(
    db: &Database,
    id: Uuid,
    (tenant_id, person_id): (Option<Uuid>, Option<Uuid>),
    now: DateTime<FixedOffset>,
) -> Result<ExecResult, DbErr> {
    exec_write(
        db,
        &Query::insert()
            .into_table(NotificationDelivery::Table)
            .columns(delivery_columns())
            .values_panic([
                id.into(),
                format!("event:{id}").into(),
                Uuid::now_v7().into(),
                "test.notice".into(),
                1_i16.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                "request".into(),
                "account".into(),
                ACCOUNT.into(),
                tenant_id.into(),
                person_id.into(),
                Option::<String>::None.into(),
                "test.notice".into(),
                Option::<Value>::None.into(),
                Option::<Uuid>::None.into(),
                Option::<Uuid>::None.into(),
                Option::<Uuid>::None.into(),
                Option::<Uuid>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                Option::<DateTime<FixedOffset>>::None.into(),
                json!({}).into(),
                "activity".into(),
                0_i16.into(),
                now.into(),
                now.into(),
                "pending".into(),
                0_i32.into(),
                now.into(),
                Option::<String>::None.into(),
                Option::<String>::None.into(),
                Option::<i16>::None.into(),
                now.into(),
                now.into(),
                now.into(),
            ])
            .to_owned(),
    )
    .await
}

async fn exec_write<S: StatementBuilder>(db: &Database, stmt: &S) -> Result<ExecResult, DbErr> {
    let tx = db.begin_write().await?;
    let result = tx.execute(stmt).await;
    match result {
        Ok(value) => {
            db.commit_write(tx).await?;
            Ok(value)
        }
        Err(error) => {
            let _ = tx.rollback().await;
            Err(error)
        }
    }
}

fn assert_fk_error<T: Debug>(result: Result<T, DbErr>, label: &str) {
    assert!(
        matches!(
            &result,
            Err(error) if matches!(
                error.sql_err(),
                Some(SqlErr::ForeignKeyConstraintViolation(_))
            )
        ),
        "{label}: expected foreign key violation, got {result:?}"
    );
}

fn assert_check_error<T: Debug>(result: Result<T, DbErr>, constraint: &str) {
    assert!(
        matches!(&result, Err(error) if error.to_string().contains(constraint)),
        "expected CHECK constraint {constraint}, got {result:?}"
    );
}
