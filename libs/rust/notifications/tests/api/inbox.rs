use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use chrono::TimeDelta;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, StreamExt};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Applied, Event, HandlerFailure, Hint, LiveBus,
    LiveBusCapabilities, LiveMessage, LogHandler, Presence, RecordRef,
};
use lorebay_database::{Database, DatabaseTimeout, WriteError, is_database_timeout};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    HostKind, InboxQuery, InboxUpdate, KindGroup, MarkError, MarkOperationError,
    NotificationConsumer, NotificationReader, NotificationType, RecipientDirectory, TypeRegistry,
    UpdateKind, core_types, find_update, list_deliveries, list_inbox, mark_read, mark_unread,
    parse_update_code, unread_count, with_moment_facts,
};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, DeriveIden};
use serde_json::json;
use uuid::Uuid;

use super::helpers::{
    InboxHarness, TestDatabase, append, append_positioned, render_context, seed_directory,
    seed_tenant_people, with_database,
};
use super::pipeline::{Directory, account_event, commit_part, consumer, fan_out, hints_for, run};

#[tokio::test]
async fn inbox_counts_leave_out_spaces_reader_cant_open() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let visible = harness.space("alice").await?;
        let hidden = harness.space("bob").await?;
        let (mut event, mut directory) = fan_out(1)?;
        event.tenant_id = Some(harness.tenant);
        event.recipients = vec![harness.person];
        directory.accounts = HashMap::from([(harness.person, harness.account)]);
        event.kind = "member.added".into();
        event.refs.space_id = Some(visible);
        let mut hidden_update = event.clone();
        hidden_update.id = Uuid::now_v7();
        hidden_update.refs.space_id = Some(hidden);
        let mut removed = hidden_update.clone();
        removed.id = Uuid::now_v7();
        removed.kind = "member.removed".into();
        removed.refs.record = Some(
            RecordRef::builder()
                .kind("person")
                .id(harness.person)
                .build(),
        );
        let mut account = account_event(1)?;
        account.account_id = Some(harness.account);
        let producer = consumer(
            core_types(),
            directory,
            Arc::new(InProcessLiveBus::default()),
            0,
        )?;
        project(db, &producer, &[event, hidden_update, removed, account]).await?;
        let (status, body) = harness.get("team", "password:alice").await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"unread": 3}));
        let (status, body) = harness.get("team", "cli_sign_in:alice").await?;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(body["code"], "caller.browser_only");
        assert_eq!(
            body["detail"],
            "This runs only in a browser signed in to http://localhost:8080."
        );
        let (status, body) = harness.get("alice", "password:bob").await?;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(body["code"], "not_found.generic");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn registered_type_fills_the_inbox_without_a_notifier() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let connection = database.connection();
        let visible = HashSet::new();
        let (event, directory) = fan_out(3)?;
        let tenant = event.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let bus = Arc::new(InProcessLiveBus::default());
        let consumer = consumer(core_types(), directory, bus.clone(), 0)?;
        db.register(consumer.clone()).await?;
        let events = append_positioned(database, &[event]).await?;
        let mut stream = bus.subscribe().await?;
        let jobs = run(db, consumer).await?;
        let projected = hints_for(&mut stream, "inbox", 3).await;
        jobs.stop().await;
        let accounts = [1, 2, 3].map(Uuid::from_u128);
        assert_eq!(
            projected?,
            BTreeSet::from(accounts),
            "the registered job publishes to each recorded recipient"
        );
        let updates = registered_updates(database, accounts, &events[0]).await?;

        let [owner, other, _] = accounts;
        let id = updates[0].id;
        let foreign = find_update(connection, Uuid::from_u128(4), &updates[0].code).await?;
        assert!(foreign.is_none(), "a code belongs to its recipient account");
        mark_read(database, &*bus, other, &[id]).await?;
        assert_eq!(unread_count(connection, owner, tenant, &visible).await?, 1);
        assert_eq!(unread_count(connection, other, tenant, &visible).await?, 1);
        assert!(
            stream.next().now_or_never().is_none(),
            "a foreign mark publishes no change"
        );
        mark_read(database, &*bus, owner, &[id, Uuid::now_v7(), id]).await?;
        assert_inbox_hint(&mut stream, owner).await?;
        mark_read(database, &*bus, owner, &[id]).await?;
        mark_unread(database, &*bus, other, &[id]).await?;
        assert_eq!(unread_count(connection, owner, tenant, &visible).await?, 0);
        assert!(
            only_update(database, owner, tenant).await?.read,
            "a repeated or foreign mark leaves the owner's choice intact"
        );
        mark_unread(database, &*bus, owner, &[id, id]).await?;
        assert_inbox_hint(&mut stream, owner).await?;
        assert_eq!(unread_count(connection, owner, tenant, &visible).await?, 1);
        assert!(!only_update(database, owner, tenant).await?.read);
        Ok(())
    })
    .await
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one departure scenario covers personal delivery and populated or empty rendering"
)]
async fn removal_reaches_the_personal_namespace() -> Result<()> {
    with_database(async |db| {
        let account = Uuid::from_u128(1);
        let personal = (Uuid::now_v7(), Uuid::now_v7());
        let actor = Uuid::now_v7();
        let (mut event, mut directory) = fan_out(1)?;
        let tenant = event.tenant_id.context("missing org")?;
        event.kind = "person.removed".into();
        event.operation = "RemovePerson".into();
        event.actor = Some(
            Actor::builder()
                .kind(ActorKind::Person)
                .person_id(actor)
                .channel(ActorChannel::Web)
                .build(),
        );
        event.metadata.insert("left".into(), json!(false));
        event
            .metadata
            .insert("canceled_tasks".into(), json!(["TK-A1", "TK-B2"]));
        let mut voluntary = event.clone();
        voluntary.id = Uuid::now_v7();
        voluntary.metadata.insert("left".into(), json!(true));
        voluntary
            .metadata
            .insert("canceled_tasks".into(), json!([]));
        directory.personal.insert(account, personal);
        directory.memberships.insert(account, vec![personal]);
        directory.kept.insert(
            event.id,
            BTreeMap::from([(tenant, "Stale org".into()), (actor, "Stale name".into())]),
        );
        *directory.names.write().unwrap() =
            HashMap::from([(tenant, "Former org".into()), (actor, "Former name".into())]);
        let bus = Arc::new(InProcessLiveBus::default());
        seed_directory(db, Some(tenant), &directory).await?;
        let consumer = consumer(core_types(), directory.clone(), bus.clone(), 0)?;
        db.register(consumer.clone()).await?;
        append(&db.database, &[event.clone(), voluntary.clone()]).await?;
        let mut inbox = bus.subscribe().await?;
        let jobs = run(db, consumer).await?;
        let projected = hints_for(&mut inbox, "inbox", 1).await;
        jobs.stop().await;
        assert_eq!(projected?, BTreeSet::from([account]));
        let rows = list_inbox(
            db.database.connection(),
            &inbox_query(account, personal.0, 10),
        )
        .await?;
        assert_eq!(rows.len(), 2, "one personal notice for each org departure");
        let row = rows.iter().find(|row| row.event_id == event.id).unwrap();
        assert_eq!(
            (row.tenant_id, row.person_id),
            (Some(personal.0), Some(personal.1))
        );
        assert_eq!(row.type_key, "tenancy.removed_from_org");
        assert_eq!(row.event_id, event.id);
        assert!(
            list_inbox(db.database.connection(), &inbox_query(account, tenant, 10))
                .await?
                .is_empty(),
            "an access-loss update stays available after the reader leaves the org"
        );
        *directory.names.write().unwrap() =
            HashMap::from([(tenant, "Cartography".into()), (actor, "Sam".into())]);
        let rendered = render_removal(&directory, account, row, (tenant, actor)).await?;
        assert_eq!(
            rendered,
            ["You were removed from Cartography by Sam · TK-A1 and TK-B2 canceled"],
            "current names win over kept names"
        );
        let left = rows
            .iter()
            .find(|row| row.event_id == voluntary.id)
            .unwrap();
        assert_eq!(
            render_removal(&directory, account, left, (tenant, actor)).await?,
            ["You left Cartography"]
        );
        Ok(())
    })
    .await
}

async fn render_removal(
    directory: &Directory,
    account: Uuid,
    row: &InboxUpdate,
    (tenant, actor): (Uuid, Uuid),
) -> Result<Vec<String>> {
    let reader = NotificationReader {
        account_id: account,
        tenant_id: row.tenant_id,
        person_id: row.person_id,
    };
    let kept = directory.moment_facts(&reader, &[row.event_id]).await?;
    let mut context = render_context()?;
    context.names = with_moment_facts(
        &row.type_key,
        directory.names(&[tenant, actor]).await?,
        kept.get(&row.event_id),
    );
    let rendered = TypeRegistry::new(core_types())?
        .render(&row.type_key, &row.fields, &context)
        .context("missing removal renderer")?;
    Ok(rendered.lines)
}

#[tokio::test]
async fn list_inbox_pages_namespace_candidates_after_host_type_disappears() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let conn = database.connection();
        let (event, mut directory) = fan_out(1)?;
        let account = Uuid::from_u128(1);
        let tenant = event.tenant_id.context("missing tenant")?;
        let other = Uuid::now_v7();
        let other_person = Uuid::now_v7();
        let recent = host_event(event.clone(), tenant);
        let mut elsewhere = host_event(event, other);
        elsewhere.id = Uuid::now_v7();
        elsewhere.occurred_at += TimeDelta::seconds(1);
        elsewhere.recipients = vec![other_person];
        let mut older = account_event(1)?;
        older.occurred_at -= TimeDelta::seconds(1);
        let bus = Arc::new(InProcessLiveBus::default());
        seed_directory(db, Some(tenant), &directory).await?;
        directory.accounts.insert(other_person, account);
        seed_tenant_people(db, other, &[other_person]).await?;
        let producer = consumer(host_types(&recent.kind)?, directory, bus.clone(), 0)?;
        let visible = [recent.refs.space_id, elsewhere.refs.space_id]
            .into_iter()
            .flatten()
            .collect();
        project(db, &producer, &[recent.clone(), older.clone(), elsewhere]).await?;
        drop(producer);
        let mut query = inbox_query(account, tenant, 1);
        let page = list_inbox(conn, &query).await?;
        assert_eq!(
            page.iter().map(|row| row.event_id).collect::<Vec<_>>(),
            [recent.id]
        );
        let host = &page[0];
        assert_host_update_fields(conn, account, tenant, host, &recent).await?;
        query.before = Some(host.id);
        let page = list_inbox(conn, &query).await?;
        assert_eq!(
            page.iter().map(|row| row.event_id).collect::<Vec<_>>(),
            [older.id]
        );
        let shared = &page[0];
        mark_read(database, &*bus, account, &[shared.id]).await?;
        assert_eq!(unread_count(conn, account, tenant, &visible).await?, 1);
        assert_eq!(unread_count(conn, account, other, &visible).await?, 1);
        assert!(
            list_inbox(conn, &inbox_query(account, other, 10))
                .await?
                .iter()
                .any(|row| row.id == shared.id && row.read)
        );
        assert_host_filters(database, account, tenant, host, &recent).await?;
        Ok(())
    })
    .await
}

async fn assert_host_update_fields(
    conn: &DatabaseConnection,
    account: Uuid,
    tenant: Uuid,
    host: &InboxUpdate,
    recent: &Event,
) -> Result<()> {
    assert_eq!(host.kind.as_deref(), Some("example.news"));
    assert_eq!(host.tenant_id, Some(tenant));
    assert_eq!(host.person_id, recent.recipients.first().copied());
    assert_eq!(host.occurred_at, recent.occurred_at);
    assert_eq!(
        host.fields.0.get("tenant_id"),
        Some(&serde_json::json!(tenant))
    );
    let lookup = find_update(conn, account, &host.code)
        .await?
        .context("missing update")?;
    assert_eq!((lookup.id, lookup.kind), (host.id, host.kind.clone()));
    Ok(())
}

#[tokio::test]
async fn inbox_excludes_inactive_updates_from_reads_and_marks() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let connection = database.connection();
        let account = Uuid::from_u128(1);
        let tenant = Uuid::now_v7();
        let bus = Arc::new(InProcessLiveBus::default());
        let update = project_account(db, bus.clone(), account, tenant).await?;

        move_generation(database, update.id, 2).await?;
        assert!(
            list_inbox(connection, &inbox_query(account, tenant, 10))
                .await?
                .is_empty()
                && find_update(connection, account, &update.code)
                    .await?
                    .is_none(),
            "an inactive generation contributes no list or code result"
        );
        assert_eq!(
            unread_count(connection, account, tenant, &HashSet::new()).await?,
            0
        );
        mark_read(database, &*bus, account, &[update.id]).await?;
        move_generation(database, update.id, 1).await?;
        assert!(
            !only_update(database, account, tenant).await?.read,
            "an inactive-only ID cannot acquire read state"
        );

        mark_read(database, &*bus, account, &[update.id]).await?;
        move_generation(database, update.id, 2).await?;
        mark_unread(database, &*bus, account, &[update.id]).await?;
        move_generation(database, update.id, 1).await?;
        assert!(
            only_update(database, account, tenant).await?.read,
            "read state follows the logical ID and an inactive-only mark cannot erase it"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mark_read_rolls_back_state_and_hint_when_publish_fails() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let account = Uuid::from_u128(1);
        let tenant = Uuid::now_v7();
        let bus = Arc::new(InProcessLiveBus::default());
        let update = project_account(db, bus.clone(), account, tenant).await?;
        let mut stream = bus.subscribe().await?;
        for timeout in [None, Some(DatabaseTimeout)] {
            let failing = MarkBus::Publish(&bus, timeout);
            let error = mark_read(database, &failing, account, &[update.id])
                .await
                .expect_err("publication must succeed before the mark can commit");
            assert_eq!(
                is_database_timeout(&error),
                timeout.is_some(),
                "the caller can classify a timeout nested in a Host publish error"
            );
            let MarkError::Write(WriteError::Operation(MarkOperationError::Publish(error))) = error
            else {
                anyhow::bail!("a failed publish must roll back the mark");
            };
            let failure = error
                .downcast_ref::<HandlerFailure>()
                .context("missing Host failure")?;
            assert_eq!(
                (failure.code, failure.step),
                ("example_bus_unready", Some("publish"))
            );
            assert_eq!(
                unread_count(database.connection(), account, tenant, &HashSet::new()).await?,
                1
            );
            bus.drain(database, Duration::ZERO).await?;
            assert!(
                stream.next().now_or_never().is_none(),
                "the outbox hint must roll back with read state"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mark_unread_drains_committed_hint_on_idempotent_retry() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let account = Uuid::from_u128(1);
        let tenant = Uuid::now_v7();
        let bus = Arc::new(InProcessLiveBus::default());
        let update = project_account(db, bus.clone(), account, tenant).await?;
        mark_read(database, &*bus, account, &[update.id]).await?;
        let mut stream = bus.subscribe().await?;

        let failing = MarkBus::Drain(&bus);
        let error = mark_unread(database, &failing, account, &[update.id])
            .await
            .expect_err("a failed handoff must be visible to the caller");
        let MarkError::Drain(error) = error else {
            anyhow::bail!("a failed handoff must report the committed mark");
        };
        let failure = error
            .downcast_ref::<HandlerFailure>()
            .context("missing Host failure")?;
        assert_eq!(
            (failure.code, failure.step),
            ("example_bus_unready", Some("drain"))
        );
        assert_eq!(
            unread_count(database.connection(), account, tenant, &HashSet::new()).await?,
            1
        );
        assert!(stream.next().now_or_never().is_none());

        // The retry must deliver the committed hint even if another publish would fail.
        mark_unread(
            database,
            &MarkBus::Publish(&bus, None),
            account,
            &[update.id],
        )
        .await?;
        assert_inbox_hint(&mut stream, account).await?;
        assert!(!only_update(database, account, tenant).await?.read);
        Ok(())
    })
    .await
}

#[derive(DeriveIden)]
enum Notification {
    Generation,
    Id,
    Table,
}

enum MarkBus<'a> {
    Drain(&'a InProcessLiveBus),
    Publish(&'a InProcessLiveBus, Option<DatabaseTimeout>),
}

impl MarkBus<'_> {
    fn inner(&self) -> &InProcessLiveBus {
        match self {
            Self::Drain(bus) | Self::Publish(bus, _) => bus,
        }
    }
}

impl LiveBus for MarkBus<'_> {
    fn capabilities(&self) -> LiveBusCapabilities {
        self.inner().capabilities()
    }

    fn publish<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.inner().publish(transaction, hints).await?;
            if let Self::Publish(_, cause) = self {
                let failure = HandlerFailure {
                    code: "example_bus_unready",
                    step: Some("publish"),
                };
                return Err(cause.map_or_else(
                    || failure.into(),
                    |cause| anyhow::Error::new(cause).context(failure),
                ));
            }
            Ok(())
        })
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        match self {
            Self::Drain(_) => Box::pin(ready(Err(HandlerFailure {
                code: "example_bus_unready",
                step: Some("drain"),
            }
            .into()))),
            Self::Publish(bus, _) => bus.drain(database, age),
        }
    }

    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        self.inner().announce(presence)
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        self.inner().wake()
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        self.inner().subscribe()
    }
}

async fn assert_inbox_hint(
    stream: &mut BoxStream<'static, LiveMessage>,
    account: Uuid,
) -> Result<()> {
    assert_eq!(
        hints_for(stream, "inbox", 1).await?,
        BTreeSet::from([account]),
        "a mark publishes to the update's account"
    );
    Ok(())
}

async fn assert_host_filters(
    database: &Database,
    account: Uuid,
    tenant: Uuid,
    host: &InboxUpdate,
    event: &Event,
) -> Result<()> {
    let connection = database.connection();
    let mut query = inbox_query(account, tenant, 10);
    query.kind = Some("example.news".into());
    query.agent_id = event.actor.as_ref().and_then(|actor| actor.agent_id);
    query.space_id = event.refs.space_id;
    assert_eq!(
        list_inbox(connection, &query)
            .await?
            .iter()
            .map(|row| row.id)
            .collect::<Vec<_>>(),
        [host.id],
        "the retired kind remains queryable with its recorded agent and space"
    );
    let mut wrong_kind = query.clone();
    wrong_kind.kind = Some("example".into());
    let mut wrong_agent = query.clone();
    wrong_agent.agent_id = Some(Uuid::now_v7());
    let mut wrong_space = query;
    wrong_space.space_id = Some(Uuid::now_v7());
    for query in [wrong_kind, wrong_agent, wrong_space] {
        assert!(
            list_inbox(connection, &query).await?.is_empty(),
            "each candidate filter must match exactly"
        );
    }
    Ok(())
}

fn host_event(mut event: Event, tenant: Uuid) -> Event {
    event.kind = "example.person_added".into();
    event.tenant_id = Some(tenant);
    event.refs.space_id = Some(Uuid::now_v7());
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(Uuid::now_v7())
            .agent_id(Uuid::now_v7())
            .channel(ActorChannel::Mcp)
            .build(),
    );
    event
}

fn host_types(event_kind: &str) -> Result<Vec<NotificationType>> {
    let mut types = core_types();
    let mut notice = types
        .iter()
        .find(|notice| notice.key == "tenancy.added_to_org")
        .context("missing tenant notice")?
        .clone();
    notice.key = "example.person_added".into();
    notice.update_kind = Some(UpdateKind::Host(HostKind {
        key: "example.news".into(),
        label: "News".into(),
        group: KindGroup::PeopleAndSpaces,
    }));
    notice.moments = BTreeMap::from([(event_kind.into(), vec![1])]);
    types.push(notice);
    Ok(types)
}

pub(super) fn inbox_query(account_id: Uuid, tenant_id: Uuid, limit: u64) -> InboxQuery {
    InboxQuery::builder()
        .account_id(account_id)
        .tenant_id(tenant_id)
        .limit(limit)
        .build()
}

async fn move_generation(database: &Database, id: Uuid, generation: i32) -> Result<()> {
    database
        .write(async |tx| {
            tx.execute(
                &Query::update()
                    .table(Notification::Table)
                    .value(Notification::Generation, generation)
                    .and_where(Expr::col(Notification::Id).eq(id))
                    .to_owned(),
            )
            .await?;
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

pub(super) async fn only_update(
    database: &Database,
    account: Uuid,
    tenant: Uuid,
) -> Result<InboxUpdate> {
    let mut updates = list_inbox(database.connection(), &inbox_query(account, tenant, 10)).await?;
    assert_eq!(
        updates.len(),
        1,
        "the Inbox must isolate the recipient's update"
    );
    updates.pop().context("missing update")
}

pub(super) async fn project(
    db: &TestDatabase,
    producer: &Arc<NotificationConsumer>,
    events: &[Event],
) -> Result<()> {
    db.register(producer.clone()).await?;
    let events = append_positioned(&db.database, events).await?;
    let read = producer.read(&db.database, &events).await?;
    for event in &events {
        assert_eq!(
            commit_part(&db.database, producer, event, &read, None).await?,
            Applied::Done
        );
    }
    Ok(())
}

async fn project_account(
    db: &TestDatabase,
    bus: Arc<InProcessLiveBus>,
    account: Uuid,
    tenant: Uuid,
) -> Result<InboxUpdate> {
    let producer = consumer(core_types(), Directory::default(), bus, 0)?;
    let mut event = account_event(1)?;
    event.account_id = Some(account);
    project(db, &producer, from_ref(&event)).await?;
    only_update(&db.database, account, tenant).await
}

async fn registered_updates(
    database: &Database,
    accounts: [Uuid; 3],
    event: &Event,
) -> Result<Vec<InboxUpdate>> {
    let connection = database.connection();
    let tenant = event.tenant_id.context("missing tenant")?;
    let mut updates = Vec::new();
    for account in accounts {
        assert!(list_deliveries(connection, account).await?.is_empty());
        let update = only_update(database, account, tenant).await?;
        assert_eq!(update.kind.as_deref(), Some("org"));
        assert_eq!(update.type_key, "tenancy.added_to_org");
        assert_eq!(update.event_id, event.id);
        assert_eq!(update.tenant_id, Some(tenant));
        assert!(update.person_id.is_some());
        assert!(parse_update_code(&update.code).is_some());
        let found = find_update(connection, account, &update.code).await?;
        assert_eq!(found.map(|row| row.id), Some(update.id));
        updates.push(update);
    }

    Ok(updates)
}
