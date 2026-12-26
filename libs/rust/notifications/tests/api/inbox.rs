use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::StatusCode;
use chrono::{TimeDelta, Utc};
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::BoxStream;
use futures_util::{FutureExt, StreamExt};
use lorebay_auth::{display_revisions_in, raise_display_revision_in};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Applied, Caller, Event, EventWake, HandlerFailure, Hint,
    KnowledgeTarget, LiveBus, LiveBusCapabilities, LiveMessage, LogHandler, NewKnowledgeEntry,
    OrgRole, Presence, RecordRef, Scope, TenantKind, VersionedKnowledgeTarget,
    create_knowledge_entry, delete_knowledge_entry,
};
use lorebay_database::{Database, DatabaseTimeout, WriteError, is_database_timeout};
use lorebay_live::{Frame, Hub, InProcessLiveBus, ScopeCheck, StreamScopes};
use lorebay_messages::Message;
use lorebay_notifications::{
    HostKind, InboxQuery, InboxUpdate, KindGroup, MarkError, MarkOperationError,
    NotificationConsumer, NotificationReader, NotificationType, RecipientDirectory, TypeRegistry,
    UpdateKind, core_types, find_update, list_deliveries, list_inbox, mark_read, mark_unread,
    parse_update_code, unread_count, with_moment_facts,
};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, DeriveIden};
use serde_json::{Value, json};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::helpers::{
    InboxHarness, TestDatabase, WAIT, append, append_positioned, render_context, seed_directory,
    seed_tenant_people, take_hints, with_database,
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
            Arc::new(InProcessLiveBus::new(100)),
            0,
        )?;
        project(db, &producer, &[event, hidden_update, removed, account]).await?;
        let (status, body) = harness.get("team", "password:alice").await?;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, json!({"new_work": 0, "unread": 3}));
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
        let bus = Arc::new(InProcessLiveBus::new(100));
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
        let bus = Arc::new(InProcessLiveBus::new(100));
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
            ["You were removed from Cartography by Sam · your agents' TK-A1 and TK-B2 canceled"],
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
        caller: None,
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
    Ok(rendered.lines.iter().map(Message::english).collect())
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
        let bus = Arc::new(InProcessLiveBus::new(100));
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
        let bus = Arc::new(InProcessLiveBus::new(100));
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
        let bus = Arc::new(InProcessLiveBus::new(100));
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
        let bus = Arc::new(InProcessLiveBus::new(100));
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

#[tokio::test]
async fn mark_read_raises_display_revision_and_sends_it_on_inbox_hint() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let connection = database.connection();
        let harness = InboxHarness::new(db).await?;
        let account = harness.account;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let update = project_account(db, bus.clone(), account, harness.tenant).await?;
        bus.drain(database, Duration::ZERO).await?;
        let before = display_revisions_in(connection, &[account]).await?[&account];
        let mut stream = bus.subscribe().await?;

        mark_read(database, &*bus, account, &[update.id]).await?;

        let after = display_revisions_in(connection, &[account]).await?[&account];
        let message = timeout(WAIT, stream.next()).await?.context("no message")?;
        let mut hints = take_hints(message)?;
        let revision = hints.pop().context("no hint")?.take_display_revision();
        assert_eq!((after, revision), (before + 1, Some(after)));
        Ok(())
    })
    .await
}

struct EveryScope;

impl ScopeCheck for EveryScope {
    fn check<'a>(&'a self, scopes: &'a [Scope]) -> BoxFuture<'a, Result<Vec<bool>>> {
        Box::pin(ready(Ok(vec![true; scopes.len()])))
    }
}

#[tokio::test]
async fn mark_read_sends_display_before_earlier_mark_seen_hint_arrives() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let harness = InboxHarness::new(db).await?;
        let account = harness.account;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let update = project_account(db, bus.clone(), account, harness.tenant).await?;
        bus.drain(database, Duration::ZERO).await?;
        let stop = CancellationToken::new();
        let hub = Hub::start(
            bus.clone(),
            EventWake::default(),
            stop.clone(),
            lorebay_live::Settings::default(),
        )
        .await?;
        let scopes = StreamScopes::builder().account_id(account).build();
        let ends_at = Utc::now() + TimeDelta::minutes(5);
        let mut feed = hub.open(scopes, Arc::new(EveryScope), ends_at);
        // A `mark_seen` commits its revision before its hint is published.
        database
            .write(async |tx| raise_display_revision_in(tx, account).await)
            .await?;

        mark_read(database, &*bus, account, &[update.id]).await?;

        let frame = timeout(WAIT, feed.next()).await?.context("stream closed")?;
        stop.cancel();
        assert!(
            matches!(&frame, Frame::Hints(hints) if hints[0].1.contains("display")),
            "{frame:?}"
        );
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
    let message = timeout(WAIT, stream.next()).await?.context("no message")?;
    let sent: Vec<_> = take_hints(message)?
        .into_iter()
        .map(|hint| (hint.scope, hint.kinds))
        .collect();
    let kinds = BTreeSet::from(["display".to_owned(), "inbox".to_owned()]);
    assert_eq!(
        sent,
        [(
            Scope::Account {
                account_id: account
            },
            kinds
        )],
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

#[tokio::test]
async fn list_inbox_returns_not_found_when_space_id_is_noncanonical() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let space = harness.space("alice").await?;
        let (status, _) = harness
            .get_uri(
                &format!("/namespaces/team/inbox?space={space}"),
                "password:alice",
            )
            .await?;
        assert_eq!(status, StatusCode::OK);
        let (status, error) = harness
            .get_uri(
                &format!("/namespaces/team/inbox?space={}", space.simple()),
                "password:alice",
            )
            .await?;
        assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
        assert_eq!(error["code"], "not_found.generic");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn inbox_list_and_show_enforce_visibility_paging_and_errors() -> Result<()> {
    with_database(async |db| {
        let harness = InboxHarness::new(db).await?;
        let (visible, alice_caller, entry, producer, acct) =
            seed_inbox_list_cases(db, &harness).await?;
        let full = assert_inbox_paging(db, &harness, &producer, acct).await?;
        assert_inbox_show_and_errors(&harness, visible, &alice_caller, &entry, &full).await
    })
    .await
}

async fn seed_inbox_list_cases(
    db: &TestDatabase,
    harness: &InboxHarness,
) -> Result<(
    Uuid,
    Caller,
    lorebay_core::KnowledgeEntry,
    Arc<NotificationConsumer>,
    Event,
)> {
    let visible = harness.space("alice").await?;
    let hidden = harness.space("bob").await?;
    let alice_caller = alice_admin_caller(harness);
    let created = harness
        .auth
        .library
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &alice_caller,
                &visible.to_string(),
                NewKnowledgeEntry::new(
                    "guide.md".to_owned(),
                    None,
                    "Guide summary".to_owned(),
                    "Guide body".to_owned(),
                )?,
            )
            .await
        })
        .await?;
    let lorebay_core::KnowledgeWriteOutcome::Direct(written) = created else {
        anyhow::bail!("expected direct knowledge entry");
    };
    let entry = written.entry;
    let (producer, events, acct) = inbox_seed_events(harness, visible, hidden, &entry)?;
    project(db, &producer, &events).await?;
    Ok((visible, alice_caller, entry, producer, acct))
}

fn alice_admin_caller(harness: &InboxHarness) -> Caller {
    Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(harness.person.to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Admin))
        .build()
}

fn inbox_seed_events(
    harness: &InboxHarness,
    visible: Uuid,
    hidden: Uuid,
    entry: &lorebay_core::KnowledgeEntry,
) -> Result<(Arc<NotificationConsumer>, Vec<Event>, Event)> {
    let entry_id: Uuid = entry.id.parse()?;
    let (mut k_event, mut directory) = fan_out(1)?;
    k_event.tenant_id = Some(harness.tenant);
    k_event.recipients = vec![harness.person];
    directory.accounts = HashMap::from([(harness.person, harness.account)]);
    k_event.kind = "knowledge.out_of_date".into();
    k_event.refs.space_id = Some(visible);
    k_event.refs.record = Some(
        RecordRef::builder()
            .kind("knowledge")
            .id(entry_id)
            .key(entry.key.clone())
            .build(),
    );
    let mut hidden_ev = k_event.clone();
    hidden_ev.id = Uuid::now_v7();
    hidden_ev.kind = "member.added".into();
    hidden_ev.refs.space_id = Some(hidden);
    hidden_ev.refs.record = None;

    let mut removed = hidden_ev.clone();
    removed.id = Uuid::now_v7();
    removed.kind = "member.removed".into();
    removed.refs.record = Some(
        RecordRef::builder()
            .kind("person")
            .id(harness.person)
            .build(),
    );
    removed.metadata = serde_json::from_value(json!({"canceled_tasks": ["T-91"]}))?;

    let mut acct = account_event(1)?;
    acct.account_id = Some(harness.account);
    let producer = consumer(
        core_types(),
        directory,
        Arc::new(InProcessLiveBus::new(100)),
        0,
    )?;
    Ok((
        producer,
        vec![k_event, hidden_ev, removed, acct.clone()],
        acct,
    ))
}

async fn assert_inbox_paging(
    db: &TestDatabase,
    harness: &InboxHarness,
    producer: &Arc<NotificationConsumer>,
    acct: Event,
) -> Result<Value> {
    // List returns 3 visible items (knowledge, removed, account), omitting hidden space.
    let (status, page) = harness
        .get_uri("/namespaces/team/inbox?limit=2", "password:alice")
        .await?;
    assert_eq!(status, StatusCode::OK, "list failed: {page}");
    assert_eq!(page["total"], 3);
    assert_eq!(page["namespace"]["slug"], "team");
    assert_eq!(page["items"].as_array().map(Vec::len), Some(2));
    let cursor = page["next_cursor"].as_str().context("next_cursor")?;
    assert!(page["items"][0]["read"].is_boolean());

    // CLI list omits read and refuses unread filter.
    let (status, cli_page) = harness
        .get_uri("/namespaces/team/inbox", "cli_sign_in:alice")
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert!(cli_page["items"][0].get("read").is_none());
    let (status, err) = harness
        .get_uri("/namespaces/team/inbox?unread=true", "cli_sign_in:alice")
        .await?;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(err["code"], "caller.browser_only");

    // Arrival between pages neither repeats nor skips items across cursor.
    let mut arrived = acct;
    arrived.id = Uuid::now_v7();
    arrived.occurred_at += TimeDelta::seconds(1);
    project(db, producer, from_ref(&arrived)).await?;
    let (status, page2) = harness
        .get_uri(
            &format!("/namespaces/team/inbox?limit=2&cursor={cursor}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(page2["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page2["next_cursor"], Value::Null);

    // Live knowledge record -> shows title/state and leaves update unread; delete -> tombstone.
    let (status, full) = harness
        .get_uri("/namespaces/team/inbox", "password:alice")
        .await?;
    assert_eq!(status, StatusCode::OK);
    Ok(full)
}

async fn assert_inbox_show_and_errors(
    harness: &InboxHarness,
    visible: Uuid,
    alice_caller: &Caller,
    entry: &lorebay_core::KnowledgeEntry,
    full: &Value,
) -> Result<()> {
    let items = full["items"].as_array().context("items")?;
    let k_code = items
        .iter()
        .find(|i| i["kind"] == "knowledge")
        .context("missing knowledge item")?["id"]
        .as_str()
        .context("knowledge id")?;
    let (status, shown) = harness
        .get_uri(
            &format!("/namespaces/team/inbox/{k_code}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(shown["not_me"], Value::Null);
    assert_eq!(shown["not_me_command"], Value::Null);
    let space_slug = shown["space"]["slug"].as_str().context("space slug")?;
    assert_eq!(shown["records"][0]["key"], entry.key);
    assert_eq!(shown["records"][0]["title"], "Guide.md");
    assert_eq!(shown["records"][0]["state"], "In force");
    assert_eq!(shown["record_id"], entry.id);
    assert_eq!(
        shown["records"][0]["read_command"],
        format!(
            "lorebay knowledge show {} --space team/{space_slug}",
            entry.key
        )
    );

    // Removing the knowledge entry swaps its detail record to a tombstone without its old title.
    harness
        .auth
        .library
        .run_write(async |write| {
            delete_knowledge_entry(
                write,
                alice_caller,
                &visible.to_string(),
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::new(None, Some(entry.id.clone()))?,
                    entry.version.context("version")?,
                )?,
            )
            .await
        })
        .await?;
    assert_removed_and_error_cases(harness, k_code, &entry.key, items).await
}

async fn assert_removed_and_error_cases(
    harness: &InboxHarness,
    k_code: &str,
    entry_key: &str,
    items: &[Value],
) -> Result<()> {
    let (status, tombstone) = harness
        .get_uri(
            &format!("/namespaces/team/inbox/{k_code}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(tombstone["records"][0]["key"], entry_key);
    assert_eq!(tombstone["records"][0]["state"], "Removed");
    assert_eq!(tombstone["record_id"], Value::Null);
    assert!(tombstone["records"][0].get("read_command").is_none());
    assert!(
        tombstone["records"][0]["title"]
            .as_str()
            .is_some_and(|title| title.starts_with("Removed by ") && title.contains(" · "))
    );

    // Space removal update shows key alone after access loss.
    let r_code = items
        .iter()
        .find(|i| i["kind"] == "space")
        .context("missing removed space item")?["id"]
        .as_str()
        .context("removed space id")?;
    let (status, lost) = harness
        .get_uri(
            &format!("/namespaces/team/inbox/{r_code}"),
            "password:alice",
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(lost["records"], json!([{"key": "T-91"}]));

    // Showing left counts untouched.
    let (status, counts) = harness.get("team", "password:alice").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(counts["unread"], 4);

    assert_inbox_error_uris(harness).await
}

async fn assert_inbox_error_uris(harness: &InboxHarness) -> Result<()> {
    for (uri, expected_status, expected_code) in [
        (
            "/namespaces/team/inbox?kind=bogus",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/namespaces/team/inbox?after=nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/namespaces/team/inbox/nope",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        (
            "/namespaces/team/inbox/up_zzzz",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            "/namespaces/team/inbox?space=bob",
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
    ] {
        let (s, e) = harness.get_uri(uri, "password:alice").await?;
        assert_eq!(s, expected_status, "{uri}: {e}");
        assert_eq!(e["code"], expected_code, "{uri}: {e}");
    }
    Ok(())
}
