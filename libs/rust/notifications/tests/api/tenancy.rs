use std::collections::BTreeMap;
use std::fmt::Debug;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset};
use lorebay_core::{Actor, ActorChannel, ActorKind, Event, RecordRef};
use lorebay_database::Database;
use lorebay_notifications::{EmailRule, TypeRegistry, core_types, list_deliveries};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, ExecResult, SqlErr, StatementBuilder};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::delivery::{TEST_ADDRESS, queue_mail};
use crate::helpers::{
    AT, TestClock, in_english, moment, named, render_context, seed_directory, seed_tenant_people,
    verbatim, with_database,
};
use crate::pipeline::fan_out;

const ACCOUNT: Uuid = Uuid::from_u128(1);
const DELETED_AT: &str = "2026-12-04T06:00:00Z";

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
        Some(vec![verbatim(
            "You were removed from Cartography by Sam · your agents' T-1 in Design and T-1 in Ops canceled",
        )])
    );
    let email = notice
        .handler
        .email_text(&fields, &context)
        .map(|text| in_english(text).lines);
    assert_eq!(
        email,
        Some(vec![verbatim(
            "Your agents' tasks T-1 in Design and T-1 in Ops were canceled.",
        )])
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
        Some(vec![verbatim(
            "You left Cartography · your agent's T-1 in a space you were in canceled",
        )])
    );
    Ok(())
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

#[test]
fn former_owner_returned_renders_two_lines_and_members_link() -> Result<()> {
    let (registry, context, tenant, actor, person, space) = returned_setup()?;
    let notice = registry
        .types_for("member.former_owner_returned", 1)
        .context("missing")?;
    let mut ev = tenancy_moment(
        "member.former_owner_returned",
        "AddMember",
        tenant,
        Some(actor),
        json!({}),
    )?;
    ev.refs.space_id = Some(space);
    ev.refs.record = Some(RecordRef::builder().kind("person").id(person).build());
    ev.recipients = vec![actor];
    let fields = notice.handler.fields(&ev).context("fields")?;
    let out = in_english(
        registry
            .render(&notice.key, &fields, &context)
            .context("render")?,
    );
    assert_eq!(
        out.lines,
        [
            verbatim("Ana Ruiz is back"),
            verbatim("They owned Annual plans before they left.")
        ]
    );
    let link = out.action.and_then(|a| a.link).context("link")?;
    assert_eq!(
        link.url.as_str(),
        "https://lorebay.example.com/acme/annual-plans/members"
    );
    assert_eq!(link.label.english(), "Open Members");
    assert!(matches!(notice.email, EmailRule::Never));
    Ok(())
}

#[test]
fn org_rejoined_uses_generic_line_and_skips_setup_link() -> Result<()> {
    let (registry, context, tenant, actor, person, _) = returned_setup()?;
    let added = registry.types_for("person.added", 1).context("missing")?;
    let mut ev = tenancy_moment(
        "person.added",
        "AddPerson",
        tenant,
        Some(actor),
        json!({"returning": true}),
    )?;
    ev.recipients = vec![person];
    let fields = added.handler.fields(&ev).context("fields")?;
    let lines = in_english(
        registry
            .render(&added.key, &fields, &context)
            .context("render")?,
    )
    .lines;
    assert_eq!(
        lines,
        [
            verbatim("You were added to Acme by Sam"),
            verbatim("Owned a private space before? Its Owner can add you back.")
        ]
    );
    ev.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(person)
            .channel(ActorChannel::WebApi)
            .build(),
    );
    assert!(added.handler.fields(&ev).is_none());
    Ok(())
}

fn returned_setup() -> Result<(
    TypeRegistry,
    lorebay_notifications::RenderContext,
    Uuid,
    Uuid,
    Uuid,
    Uuid,
)> {
    let (tenant, actor, person, space) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    let mut ctx = render_context()?;
    ctx.web_base = Some(Url::parse("https://lorebay.example.com")?);
    ctx.space_paths.insert(space, "acme/annual-plans".into());
    ctx.names = BTreeMap::from([
        (tenant, named("Acme")),
        (actor, named("Sam")),
        (person, named("Ana Ruiz")),
        (space, named("Annual plans")),
    ]);
    Ok((
        TypeRegistry::new(core_types())?,
        ctx,
        tenant,
        actor,
        person,
        space,
    ))
}
