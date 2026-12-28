use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::{FutureExt, StreamExt};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Event, HandlerFailure, LiveBus, LogHandler, RecordRef,
};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Category, Choice, CurrentNotification, DEFAULT_DIGEST_TIMER, DIGEST_TYPE_KEY, DeliveryState,
    EmailClass, EmailPace, EmailRule, InboxQuery, InboxUpdate, NotificationClass,
    NotificationConsumer, NotificationFacts, NotificationType, PipelineSettings,
    RecipientDirectory, RelayCopy, RowPlace, TypeRegistry, UpdateKind, core_types, list_deliveries,
    list_inbox, mark_read, set_notification_preference, update_id,
};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, PurgeFunction, PurgeRequest,
    PurgeStep, Scope, ScopeKind, erase,
};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, IntoIden, Query};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden};
use serde_json::json;
use uuid::Uuid;

use super::delivery::{
    TEST_ADDRESS, account_mail, always, declaration, delivery_when, email_consumer, queue_mail,
};
use super::digest::{add_member, run_digest, seed_schedule};
use super::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, append_positioned, released, run_worker,
    seed_directory, seed_tenant_people, with_database, worker_settings,
};
use super::inbox::inbox_query;
use super::pipeline::{Directory, commit_part, fan_out, hints_for};
use super::relay::{ACCOUNT, MARKER, PROMPT, RelayScenario, copies};
use super::retention::sweep;
use super::types::comment_moment;

const ASKED: &str = "test.waiting_question";
const NOTICE: &str = "test.space_notice";
const PURGE: &str = "notifications.rows";
const MAX_STEPS: usize = 20;
const INSERT_ROWS: usize = 50;
const ACCOUNT_TABLES: [(&str, &str); 9] = [
    ("digest_setting", "account_id"),
    ("notification", "account_id"),
    ("notification_batch_window", "account_id"),
    ("notification_code", "account_id"),
    ("notification_code_length", "account_id"),
    ("notification_delivery", "recipient_id"),
    ("notification_preference", "account_id"),
    ("notification_read", "account_id"),
    ("notification_relay_item", "account_id"),
];
const TENANT_TABLES: [(&str, &str); 4] = [
    ("notification", "tenant_id"),
    ("notification_batch_window", "tenant_id"),
    ("notification_delivery", "tenant_id"),
    ("notification_relay_item", "tenant_id"),
];

#[tokio::test]
async fn space_purge_removes_updates_and_holds_codes() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(2)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let accounts = [Uuid::from_u128(1), Uuid::from_u128(2)];
        let space = Uuid::now_v7();
        let both = in_space(&base, space);
        let mut first_only = in_space(&base, space);
        first_only.recipients = vec![person(2, 1)];
        let kept = in_space(&base, Uuid::now_v7());
        let events = [both.clone(), first_only.clone(), kept.clone()];
        project(db, &directory, &events).await?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let read = update_ids(db, &accounts[..1], tenant, &[both.id]).await?;
        mark_read(&db.database, &*bus, accounts[0], &read).await?;
        let purged = update_ids(db, &accounts, tenant, &[both.id, first_only.id]).await?;
        let others = update_ids(db, &accounts, tenant, &[kept.id]).await?;
        let mut hints = bus.subscribe().await?;

        let scope = Scope::builder().kind(ScopeKind::Space).id(space).build();
        delete_and_purge(db, &purges(bus.clone()), scope, Some(tenant)).await?;
        for account in accounts {
            assert_eq!(
                inbox_events(db, account, tenant).await?,
                vec![kept.id],
                "a deleted space keeps no Inbox update"
            );
            assert_eq!(
                intent_sources(db, account).await?,
                vec![format!("event:{}", kept.id)],
                "a deleted space owes no email"
            );
        }
        assert_eq!(
            reads(db, accounts[0]).await?,
            0,
            "a purged update keeps no read state"
        );
        assert_eq!(
            awaiting(db, &purged).await?,
            vec![true; 3],
            "a purged update's code stays reserved until retention anchors its hold"
        );
        assert_eq!(
            awaiting(db, &others).await?,
            vec![false; 2],
            "another space's codes are untouched"
        );
        bus.drain(&db.database, Duration::ZERO).await?;
        assert_eq!(
            hints_for(&mut hints, "inbox", 2).await?,
            BTreeSet::from(accounts)
        );
        assert!(
            hints.next().now_or_never().is_none(),
            "the purge hints each affected account once"
        );
        assert_held_from_sweep(db, bus, &purged).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn space_purge_resumes_after_full_batch() -> Result<()> {
    with_database(async |db| {
        let account = Uuid::from_u128(1);
        let tenant = Uuid::from_u128(999);
        let (space, kept) = (Uuid::now_v7(), Uuid::now_v7());
        seed_tenant_people(db, tenant, &[person(1, 1)]).await?;
        insert_updates(db, (account, tenant), space, 251).await?;
        insert_updates(db, (account, tenant), kept, 5).await?;
        let purges = purges(Arc::new(InProcessLiveBus::new(100)));
        let scope = Scope::builder().kind(ScopeKind::Space).id(space).build();

        let steps = delete_and_purge(db, &purges, scope, Some(tenant)).await?;
        let first = steps
            .iter()
            .find(|(name, _)| *name == PURGE)
            .map(|(_, step)| step)
            .context("the notifications purge runs for a deleted space")?;
        assert!(
            !first.done
                && first
                    .last_key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("1:")),
            "a step stops inside the updates once its batch is full"
        );
        assert!(
            space_updates(db, account, tenant, space).await?.is_empty(),
            "the next step resumes after the full batch"
        );
        assert_eq!(
            space_updates(db, account, tenant, kept).await?.len(),
            5,
            "another space keeps its updates"
        );
        assert_eq!(
            counters(db, account).await?,
            0,
            "the purge locks an account without creating its code counter"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn file_purge_removes_updates_naming_file() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(1)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let space = Uuid::now_v7();
        let (file, other) = (Uuid::now_v7(), Uuid::now_v7());
        let mut named = in_space(&base, space);
        named.refs.record = Some(file_ref(file));
        let mut inside = in_space(&base, space);
        inside.refs.record = Some(
            RecordRef::builder()
                .id(Uuid::now_v7())
                .kind("comment")
                .build(),
        );
        inside.refs.outermost = Some(file_ref(file));
        let mut elsewhere = in_space(&base, space);
        elsewhere.refs.record = Some(file_ref(other));
        project(db, &directory, &[named, inside, elsewhere.clone()]).await?;

        let purges = purges(Arc::new(InProcessLiveBus::new(100)));
        let scope = Scope::builder().kind(ScopeKind::File).id(file).build();
        delete_and_purge(db, &purges, scope, Some(tenant)).await?;

        let account = Uuid::from_u128(1);
        assert_eq!(
            inbox_events(db, account, tenant).await?,
            vec![elsewhere.id],
            "a deleted file keeps no update naming it as its record or outermost record"
        );
        assert_eq!(
            intent_sources(db, account).await?,
            vec![format!("event:{}", elsewhere.id)],
            "a deleted file owes no email"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn comment_mentions_hold_codes_across_file_and_proposal_purge_and_replay() -> Result<()> {
    with_database(async |db| {
        let (template, directory) = fan_out(1)?;
        let tenant = template.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let registry = Arc::new(TypeRegistry::new(core_types())?);
        let consumer = |surfaces| {
            NotificationConsumer::new(
                registry.clone(),
                PipelineSettings::builder()
                    .directory(Arc::new(directory.clone()) as Arc<dyn RecipientDirectory>)
                    .bus(bus.clone() as Arc<dyn LiveBus>)
                    .released(released(surfaces))
                    .build(),
            )
        };
        let account = Uuid::from_u128(1);
        let mut held = Vec::new();
        for (kind, key, scope_kind) in [
            ("file", "F-2", ScopeKind::File),
            ("proposal", "K-2", ScopeKind::Record),
        ] {
            let mut event = comment_moment(kind, key, template.recipients[0])?;
            event.tenant_id = Some(tenant);
            let record = Uuid::now_v7();
            event.metadata.insert("record_id".into(), json!(record));
            event.refs.outermost.as_mut().unwrap().id = Uuid::now_v7();
            let [event]: [Event; 1] = append_positioned(&db.database, &[event])
                .await?
                .try_into()
                .unwrap();
            let scope = Scope {
                kind: scope_kind,
                id: record,
            };
            project_mention(db, &consumer(&[]), &event).await?;
            assert!(inbox_events(db, account, tenant).await?.is_empty());
            let enabled = consumer(&["comments"]);
            project_mention(db, &enabled, &event).await?;
            assert_eq!(inbox_events(db, account, tenant).await?, vec![event.id]);
            held.extend(update_ids(db, &[account], tenant, &[event.id]).await?);
            assert!(intent_sources(db, account).await?.is_empty());
            delete_and_purge(db, &purges(bus.clone()), scope, Some(tenant)).await?;
            project_mention(db, &enabled, &event).await?;
            assert!(inbox_events(db, account, tenant).await?.is_empty());
        }
        assert_held_from_sweep(db, bus, &held).await?;
        Ok(())
    })
    .await
}

async fn project_mention(
    db: &TestDatabase,
    consumer: &NotificationConsumer,
    event: &Event,
) -> Result<()> {
    let read = consumer.read(&db.database, from_ref(event)).await?;
    commit_part(&db.database, consumer, event, &read, None).await?;
    Ok(())
}

#[tokio::test]
async fn tenant_purge_keeps_deletion_notice() -> Result<()> {
    with_database(async |db| {
        let (added, mut directory) = fan_out(2)?;
        let tenant = added.tenant_id.context("missing tenant")?;
        let accounts = [Uuid::from_u128(1), Uuid::from_u128(2)];
        for account in accounts {
            directory
                .personal
                .insert(account, (Uuid::now_v7(), Uuid::now_v7()));
        }
        set_zones(&directory, &accounts)?;
        seed_directory(db, Some(tenant), &directory).await?;
        let mut deleted = added.clone();
        deleted.id = Uuid::now_v7();
        deleted.kind = "tenant.deleted".into();
        deleted.operation = "DeleteTenant".into();
        let types: Vec<_> = core_types().into_iter().chain([asked_type()]).collect();
        project_with(
            db,
            types.clone(),
            &directory,
            &[added.clone(), asked(&added)?],
        )
        .await?;
        let purges = purges(Arc::new(InProcessLiveBus::new(100)));
        let scope = Scope::builder().kind(ScopeKind::Tenant).id(tenant).build();
        erase_with(db, &purges, &erasure(scope, None, ErasureCause::Deletion)).await?;
        project_with(db, types, &directory, from_ref(&deleted)).await?;
        assert_eq!(
            empty(scoped_rows(db, &TENANT_TABLES, tenant).await?),
            Vec::<&str>::new(),
            "the org holds every kind of scoped row before its purge"
        );

        purge(db, &purges, scope).await?;
        assert_eq!(
            scoped_rows(db, &TENANT_TABLES, tenant).await?,
            TENANT_TABLES.map(|(table, _)| (table, 0)).to_vec(),
            "a deleted org keeps no update, intent, relay item or batching window"
        );
        for account in accounts {
            let personal = directory.personal[&account].0;
            assert_eq!(
                inbox_events(db, account, personal).await?,
                vec![deleted.id],
                "the org's deletion notice stays in each member's Personal namespace"
            );
            assert_eq!(
                intent_sources(db, account).await?,
                vec![format!("event:{}", deleted.id)],
                "the org's deletion still owes its email"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn account_purge_removes_every_account_row() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(2)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let (gone, kept) = (Uuid::from_u128(1), Uuid::from_u128(2));
        set_zones(&directory, &[gone, kept])?;
        let event = asked(&base)?;
        project_with(db, vec![asked_type()], &directory, from_ref(&event)).await?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let clock = TestClock::new(AT.parse::<DateTime<Utc>>()?);
        for account in [gone, kept] {
            let updates = update_ids(db, &[account], tenant, &[event.id]).await?;
            mark_read(&db.database, &*bus, account, &updates).await?;
            set_notification_preference(&db.database, account, Category::WaitingOnYou, Choice::Off)
                .await?;
            seed_schedule(db, &clock, account, (7, "UTC"), DEFAULT_DIGEST_TIMER).await?;
            assert_eq!(
                empty(scoped_rows(db, &ACCOUNT_TABLES, account).await?),
                Vec::<&str>::new(),
                "each account holds every kind of notification row before the purge"
            );
        }

        let scope = Scope::builder().kind(ScopeKind::Account).id(gone).build();
        delete_and_purge(db, &purges(bus), scope, None).await?;

        assert_eq!(
            scoped_rows(db, &ACCOUNT_TABLES, gone).await?,
            ACCOUNT_TABLES.map(|(table, _)| (table, 0)).to_vec(),
            "a deleted account keeps no notification row"
        );
        assert_eq!(
            empty(scoped_rows(db, &ACCOUNT_TABLES, kept).await?),
            Vec::<&str>::new(),
            "another account keeps every row"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn account_purge_finishes_in_one_step_when_account_has_no_rows() -> Result<()> {
    with_database(async |db| {
        let account = Uuid::now_v7();
        let purges = purges(Arc::new(InProcessLiveBus::new(100)));
        let scope = Scope::builder()
            .kind(ScopeKind::Account)
            .id(account)
            .build();
        erase_with(db, &purges, &erasure(scope, None, ErasureCause::Deletion)).await?;
        let function = purges
            .iter()
            .find(|function| {
                function.name() == PURGE && function.scope_kind() == ScopeKind::Account
            })
            .context("the notifications purge covers a deleted account")?;

        let step = purge_step(db, function.as_ref(), &scope, None).await?;
        assert!(step.done, "an account without rows needs one step");
        assert_eq!(
            scoped_rows(db, &ACCOUNT_TABLES, account).await?,
            ACCOUNT_TABLES.map(|(table, _)| (table, 0)).to_vec(),
            "the purge creates no row, not even a code counter"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn consumer_writes_no_update_or_intent_when_space_is_deleted() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(2)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let deleted_space = Uuid::now_v7();
        let erasure = erasure(
            Scope::builder()
                .kind(ScopeKind::Space)
                .id(deleted_space)
                .build(),
            Some(tenant),
            ErasureCause::Deletion,
        );
        tombstone(db, &erasure).await?;
        let mut deleted = notice(&base);
        deleted.refs.space_id = Some(deleted_space);
        let mut kept = notice(&base);
        kept.refs.space_id = Some(Uuid::now_v7());
        project(db, &directory, &[deleted, kept.clone()]).await?;

        for account in [Uuid::from_u128(1), Uuid::from_u128(2)] {
            assert_eq!(
                inbox_events(db, account, tenant).await?,
                vec![kept.id],
                "a deleted space keeps no Inbox update"
            );
            assert_eq!(
                intent_sources(db, account).await?,
                vec![format!("event:{}", kept.id)],
                "a deleted space owes no email"
            );
            assert_eq!(
                codes(db, account).await?,
                1,
                "a deleted space's moment reserves no update code"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn consumer_keeps_update_when_record_is_removed() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(1)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let record = Uuid::now_v7();
        let erasure = erasure(
            Scope::builder().kind(ScopeKind::Record).id(record).build(),
            Some(tenant),
            ErasureCause::Removal,
        );
        tombstone(db, &erasure).await?;
        let mut event = notice(&base);
        event.refs.space_id = Some(Uuid::now_v7());
        event.refs.record = Some(RecordRef::builder().id(record).kind("task").build());
        project(db, &directory, from_ref(&event)).await?;

        let account = Uuid::from_u128(1);
        assert_eq!(
            inbox_events(db, account, tenant).await?,
            vec![event.id],
            "removed content keeps its moment's Inbox update"
        );
        assert_eq!(
            intent_sources(db, account).await?,
            vec![format!("event:{}", event.id)],
            "removed content still owes its moment's email"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn consumer_writes_no_row_when_account_is_deleted() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(2)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let (deleted, kept) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let erasure = erasure(
            Scope::builder()
                .kind(ScopeKind::Account)
                .id(deleted)
                .build(),
            None,
            ErasureCause::Deletion,
        );
        tombstone(db, &erasure).await?;
        let event = notice(&base);
        project(db, &directory, from_ref(&event)).await?;

        assert_eq!(inbox_events(db, kept, tenant).await?, vec![event.id]);
        assert_eq!(
            intent_sources(db, kept).await?,
            vec![format!("event:{}", event.id)]
        );
        assert_eq!(codes(db, kept).await?, 1);
        assert!(
            inbox_events(db, deleted, tenant).await?.is_empty(),
            "a deleted account receives no Inbox update"
        );
        assert!(
            intent_sources(db, deleted).await?.is_empty(),
            "a deleted account is owed no email"
        );
        assert_eq!(
            (codes(db, deleted).await?, counters(db, deleted).await?),
            (0, 0),
            "a deleted account gets no update code or code counter"
        );
        let (mut email, mut erased) = account_mail(1, AT.parse()?)?;
        email.kind = "account.email_changed".into();
        email
            .metadata
            .insert("had_previous_address".into(), json!(true));
        erased.previous_failure = Some(HandlerFailure {
            code: "erased_address_must_not_be_read",
            step: None,
        });
        project_with(db, core_types(), &erased, &[email]).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn consumer_writes_no_row_when_file_is_deleted() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(1)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let file = Uuid::now_v7();
        let erasure = erasure(
            Scope::builder().kind(ScopeKind::File).id(file).build(),
            Some(tenant),
            ErasureCause::Deletion,
        );
        tombstone(db, &erasure).await?;
        let mut event = notice(&base);
        event.refs.space_id = Some(Uuid::now_v7());
        event.refs.record = Some(RecordRef::builder().id(file).kind("file").build());
        project(db, &directory, from_ref(&event)).await?;

        let account = Uuid::from_u128(1);
        assert!(
            inbox_events(db, account, tenant).await?.is_empty(),
            "a deleted file keeps no Inbox update"
        );
        assert!(
            intent_sources(db, account).await?.is_empty(),
            "a deleted file owes no email"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn consumer_writes_only_personal_update_when_tenant_is_deleted() -> Result<()> {
    with_database(async |db| {
        let (base, mut directory) = fan_out(2)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        let accounts = [Uuid::from_u128(1), Uuid::from_u128(2)];
        for account in accounts {
            directory
                .personal
                .insert(account, (Uuid::now_v7(), Uuid::now_v7()));
        }
        seed_directory(db, Some(tenant), &directory).await?;
        let scope = Scope::builder().kind(ScopeKind::Tenant).id(tenant).build();
        tombstone(db, &erasure(scope, None, ErasureCause::Deletion)).await?;
        let mut personal = asked_type();
        personal.row = RowPlace::PersonalNamespace;
        // The first event's write claims the batch's prefix; the second reserves in its own write.
        let events = [asked(&base)?, asked(&base)?];
        project_with(db, vec![personal], &directory, &events).await?;

        for account in accounts {
            let namespace = directory.personal[&account].0;
            assert_eq!(
                inbox_events(db, account, namespace)
                    .await?
                    .into_iter()
                    .collect::<BTreeSet<_>>(),
                events.iter().map(|event| event.id).collect(),
                "a live Personal namespace keeps the moment's Inbox updates"
            );
            assert!(
                intent_sources(db, account).await?.is_empty(),
                "a deleted tenant owes no batched email"
            );
        }
        assert_eq!(
            scoped_rows(db, &TENANT_TABLES, tenant).await?,
            TENANT_TABLES.map(|(table, _)| (table, 0)).to_vec(),
            "a deleted tenant gets no update, intent, batching window or relay item"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn consumer_holds_code_when_space_is_deleted_during_batch() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(1)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let account = Uuid::from_u128(1);
        let deleted_space = Uuid::now_v7();
        let clock = Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?));
        let consumer = email_consumer(
            vec![notice_type()],
            directory,
            Arc::new(InProcessLiveBus::new(100)),
            clock,
            vec![EmailClass::Transactional],
        )?;
        let appended = [
            in_space(&base, Uuid::now_v7()),
            in_space(&base, deleted_space),
        ];
        let events = append_positioned(&db.database, &appended).await?;
        let [kept, deleted] = events.as_slice() else {
            anyhow::bail!("the log assigns both events a position");
        };
        let read = consumer.read(&db.database, &events).await?;
        // The first write assigns codes for the batch's prefix, which holds both events here.
        commit_part(&db.database, &consumer, kept, &read, None).await?;
        let scope = Scope::builder()
            .kind(ScopeKind::Space)
            .id(deleted_space)
            .build();
        tombstone(db, &erasure(scope, Some(tenant), ErasureCause::Deletion)).await?;
        commit_part(&db.database, &consumer, deleted, &read, None).await?;

        assert_eq!(
            inbox_events(db, account, tenant).await?,
            vec![kept.id],
            "a space deleted during the batch keeps no Inbox update"
        );
        assert_eq!(
            intent_sources(db, account).await?,
            vec![format!("event:{}", kept.id)],
            "a space deleted during the batch owes no email"
        );
        assert_eq!(
            awaiting(db, &[update_id(deleted, account, NOTICE)]).await?,
            vec![true],
            "a code assigned before the deletion stays reserved until retention anchors its hold"
        );
        assert_eq!(
            awaiting(db, &[update_id(kept, account, NOTICE)]).await?,
            vec![false],
            "a kept update's code is untouched"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn delivery_worker_skips_intent_when_space_is_deleted() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?));
        let (account, directory, [deleted, kept]) = queue_space_notices(db, &clock).await?;
        let deleted_space = deleted.refs.space_id.context("missing space")?;
        let tenant = Uuid::now_v7();
        let erasure = erasure(
            Scope::builder()
                .kind(ScopeKind::Space)
                .id(deleted_space)
                .build(),
            Some(tenant),
            ErasureCause::Deletion,
        );
        tombstone(db, &erasure).await?;

        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(directory, clock, notifier.clone(), None)?;
        let jobs = run_worker(db, TypeRegistry::new(vec![notice_type()])?, settings).await?;
        let settled = delivery_when(db, account, |row| {
            row.source_key == format!("event:{}", kept.id) && row.state != DeliveryState::Pending
        })
        .await;
        jobs.stop().await;
        settled?;

        let rows = list_deliveries(db.database.connection(), account).await?;
        let skipped = rows
            .iter()
            .find(|row| row.source_key == format!("event:{}", deleted.id))
            .context("the deleted space's intent stays recorded")?;
        assert_eq!(
            (
                skipped.state,
                skipped.reason.as_deref(),
                skipped.address.as_deref()
            ),
            (DeliveryState::Skipped, Some("no_access"), None),
            "an intent under a deleted space is skipped, not sent"
        );
        let sent: Vec<_> = notifier
            .emails()
            .into_iter()
            .map(|email| email.to)
            .collect();
        assert_eq!(
            sent,
            vec![TEST_ADDRESS.to_owned()],
            "a deleted space sends no email while a kept space's email goes out"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn relay_and_digest_jobs_write_nothing_when_tenant_is_deleted() -> Result<()> {
    with_database(async |db| {
        let at = "2026-12-04T10:00:00Z".parse::<DateTime<Utc>>()?;
        let relay = RelayScenario::new(at, "UTC")?;
        // Relay partitions run in tenant order, so the kept tenant's copy lands only after the deleted tenant's turn.
        let (tenant, other_tenant) = (Uuid::from_u128(1_000), Uuid::from_u128(2_000));
        let mut kept = relay.event(PROMPT, at, MARKER);
        kept.tenant_id = Some(other_tenant);
        let mut deleted = relay.event(PROMPT, at, ACCOUNT);
        deleted.tenant_id = Some(tenant);
        let slot = "2026-12-04T07:00:00Z".parse::<DateTime<Utc>>()?;
        let clock = Arc::new(TestClock::new(slot - TimeDelta::hours(1)));
        let (gone, kept_account) = (Uuid::from_u128(3), Uuid::from_u128(4));
        seed_tenant_people(db, other_tenant, &[relay.person(MARKER), kept_account]).await?;
        seed_tenant_people(db, tenant, &[relay.person(ACCOUNT), gone]).await?;
        relay.apply(db, &[kept, deleted]).await?;
        let mut directory = Directory::default();
        add_member(&mut directory, gone, tenant, gone, "UTC");
        add_member(
            &mut directory,
            kept_account,
            other_tenant,
            kept_account,
            "UTC",
        );
        for account in [gone, kept_account] {
            seed_schedule(db, &clock, account, (7, "UTC"), DEFAULT_DIGEST_TIMER).await?;
        }

        let erasure = erasure(
            Scope::builder().kind(ScopeKind::Tenant).id(tenant).build(),
            None,
            ErasureCause::Deletion,
        );
        tombstone(db, &erasure).await?;
        relay
            .tick(db, at + TimeDelta::seconds(15), MARKER, 1)
            .await?;
        clock.set(slot);
        run_digest(
            db,
            &directory,
            &clock,
            DEFAULT_DIGEST_TIMER,
            (kept_account, 1),
        )
        .await?;

        verify_deleted_tenant_outputs(db, gone, slot).await?;
        Ok(())
    })
    .await
}

async fn verify_deleted_tenant_outputs(
    db: &TestDatabase,
    gone: Uuid,
    slot: DateTime<Utc>,
) -> Result<()> {
    assert!(
        copies(db, ACCOUNT).await?.is_empty(),
        "a deleted tenant owes no relay copy"
    );
    let digests: Vec<_> = list_deliveries(db.database.connection(), gone)
        .await?
        .into_iter()
        .filter(|row| row.type_key == DIGEST_TYPE_KEY)
        .collect();
    assert!(digests.is_empty(), "a deleted tenant owes no digest");
    assert_eq!(
        next_slot(db, gone).await?,
        slot + TimeDelta::days(1),
        "a dropped digest intent still moves the schedule on"
    );
    Ok(())
}

async fn queue_space_notices(
    db: &TestDatabase,
    clock: &Arc<TestClock>,
) -> Result<(Uuid, Directory, [Event; 2])> {
    let (base, mut directory) = account_mail(1, AT.parse::<DateTime<Utc>>()?)?;
    let account = base.account_id.context("missing account")?;
    let events = [notice(&base), notice(&base)].map(|mut event| {
        event.refs.space_id = Some(Uuid::now_v7());
        event
    });
    for event in &events {
        directory.current.insert(
            (account, event.id),
            CurrentNotification::Ready(NotificationFacts::default()),
        );
    }
    queue_mail(db, vec![notice_type()], &directory, clock, &events).await?;
    Ok((account, directory, events))
}

async fn next_slot(db: &TestDatabase, account: Uuid) -> Result<DateTime<Utc>> {
    let query = Query::select()
        .expr(Expr::col(Alias::new("next_slot_at")))
        .from(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    let row = db
        .database
        .connection()
        .query_one(&query)
        .await?
        .context("the account keeps its digest setting")?;
    Ok(row.try_get_by_index(0)?)
}

#[derive(Clone, Copy, DeriveIden)]
enum Notification {
    AccountId,
    Code,
    CreatedAt,
    EventId,
    Fields,
    Generation,
    Id,
    ObjectRefs,
    OccurredAt,
    PersonId,
    SpaceId,
    Table,
    TenantId,
    TypeKey,
}

#[derive(DeriveIden)]
enum NotificationCode {
    AccountId,
    AwaitingDisappearance,
    HeldUntil,
    NotificationId,
    Table,
}

#[derive(DeriveIden)]
enum NotificationCodeLength {
    AccountId,
    Table,
}

pub(super) fn erasure(scope: Scope, tenant: Option<Uuid>, cause: ErasureCause) -> Erasure {
    Erasure::builder()
        .scope(scope)
        .tenant_id(tenant)
        .space_id(None::<Uuid>)
        .cause(cause)
        .class(PurgeClass::Day)
        .build()
}

fn purges(bus: Arc<InProcessLiveBus>) -> Vec<Arc<dyn PurgeFunction>> {
    [
        lorebay_storage::purge_functions(),
        lorebay_notifications::purge_functions(bus),
    ]
    .concat()
}

pub(super) async fn tombstone(db: &TestDatabase, erasure: &Erasure) -> Result<()> {
    let purges = purges(Arc::new(InProcessLiveBus::new(100)));
    erase_with(db, &purges, erasure).await
}

async fn erase_with(
    db: &TestDatabase,
    purges: &[Arc<dyn PurgeFunction>],
    erasure: &Erasure,
) -> Result<()> {
    let registry = ErasureRegistry::new(purges.to_vec(), Vec::new())?;
    db.database
        .write(async |tx| erase(tx, &registry, from_ref(erasure), &ErasureParts::new()).await)
        .await?;
    Ok(())
}

async fn delete_and_purge(
    db: &TestDatabase,
    purges: &[Arc<dyn PurgeFunction>],
    scope: Scope,
    tenant: Option<Uuid>,
) -> Result<Vec<(&'static str, PurgeStep)>> {
    erase_with(db, purges, &erasure(scope, tenant, ErasureCause::Deletion)).await?;
    purge(db, purges, scope).await
}

/// Drives each function registered for the scope's deletion to done, one write per step, as the purge job does.
async fn purge(
    db: &TestDatabase,
    purges: &[Arc<dyn PurgeFunction>],
    scope: Scope,
) -> Result<Vec<(&'static str, PurgeStep)>> {
    let mut functions: Vec<_> = purges
        .iter()
        .filter(|function| {
            function.scope_kind() == scope.kind && function.cause() == ErasureCause::Deletion
        })
        .collect();
    functions.sort_by_key(|function| function.name());
    let mut steps = Vec::new();
    for function in functions {
        let mut from = None;
        loop {
            anyhow::ensure!(steps.len() < MAX_STEPS, "the purge did not finish");
            let step = purge_step(db, function.as_ref(), &scope, from.as_deref()).await?;
            steps.push((function.name(), step.clone()));
            if step.done {
                break;
            }
            assert!(
                step.last_key > from,
                "a step that isn't done moves its key past where it started"
            );
            from = step.last_key;
        }
    }
    Ok(steps)
}

async fn purge_step(
    db: &TestDatabase,
    function: &dyn PurgeFunction,
    scope: &Scope,
    from: Option<&str>,
) -> Result<PurgeStep> {
    let request = PurgeRequest {
        step_rows: 250,
        scope,
        from,
        to: None,
        class: PurgeClass::Day,
        part: None,
    };
    Ok(db
        .database
        .write(async |tx| function.purge(tx, &request).await)
        .await?)
}

fn notice(base: &Event) -> Event {
    let mut event = base.clone();
    event.id = Uuid::now_v7();
    event.kind = NOTICE.into();
    event
}

fn notice_type() -> NotificationType {
    let mut notice = declaration(NOTICE, NotificationClass::Transactional, always());
    notice.update_kind = Some(UpdateKind::Space);
    notice
}

fn in_space(base: &Event, space: Uuid) -> Event {
    let mut event = notice(base);
    event.refs.space_id = Some(space);
    event
}

fn file_ref(id: Uuid) -> RecordRef {
    RecordRef::builder().id(id).kind("file").build()
}

/// The person `fan_out(count)` maps to `account`.
fn person(count: u128, account: u128) -> Uuid {
    Uuid::from_u128(10_000 + count - account)
}

fn asked(base: &Event) -> Result<Event> {
    let mut event = base.clone();
    event.id = Uuid::now_v7();
    event.kind = ASKED.into();
    event.refs.space_id = Some(Uuid::now_v7());
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(*base.recipients.first().context("missing person")?)
            .agent_id(Uuid::now_v7())
            .channel(ActorChannel::Mcp)
            .build(),
    );
    Ok(event)
}

/// An agent's batched question with a relay copy: an update, a code, an intent, a window and a relay item.
fn asked_type() -> NotificationType {
    let mut notice = declaration(
        ASKED,
        NotificationClass::Activity {
            category: Some(Category::WaitingOnYou),
        },
        EmailRule::ByCategory {
            pace: EmailPace::Batched,
        },
    );
    notice.update_kind = Some(UpdateKind::Space);
    notice.relay_copy = RelayCopy::On;
    notice
}

fn set_zones(directory: &Directory, accounts: &[Uuid]) -> Result<()> {
    directory
        .zones
        .write()
        .map_err(|error| anyhow::anyhow!("{error}"))?
        .extend(accounts.iter().map(|&account| (account, "UTC".to_owned())));
    Ok(())
}

async fn project(db: &TestDatabase, directory: &Directory, events: &[Event]) -> Result<()> {
    project_with(db, vec![notice_type()], directory, events).await
}

async fn project_with(
    db: &TestDatabase,
    types: Vec<NotificationType>,
    directory: &Directory,
    events: &[Event],
) -> Result<()> {
    let clock = Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?));
    queue_mail(db, types, directory, &clock, events).await
}

/// Inserts updates at `AT` with no code reservation or code counter, which the consumer always writes with them.
pub(super) async fn insert_updates(
    db: &TestDatabase,
    (account, tenant): (Uuid, Uuid),
    space: Uuid,
    count: usize,
) -> Result<()> {
    let at = AT.parse::<DateTime<Utc>>()?.fixed_offset();
    let rows: Vec<_> = (0..count)
        .map(|index| {
            [
                Expr::val(Uuid::now_v7()),
                Expr::val(1),
                Expr::val(format!("up_{index:04}")),
                Expr::val(account),
                Expr::val(tenant),
                Expr::val(person(1, 1)),
                Expr::val(Uuid::now_v7()),
                Expr::val(at),
                Expr::val(NOTICE),
                Expr::val(json!({})),
                Expr::val(space),
                Expr::val(json!({})),
                Expr::val(at),
            ]
        })
        .collect();
    db.database
        .write(async |tx| {
            for chunk in rows.chunks(INSERT_ROWS) {
                let mut insert = Query::insert();
                insert.into_table(Notification::Table).columns([
                    Notification::Id,
                    Notification::Generation,
                    Notification::Code,
                    Notification::AccountId,
                    Notification::TenantId,
                    Notification::PersonId,
                    Notification::EventId,
                    Notification::OccurredAt,
                    Notification::TypeKey,
                    Notification::ObjectRefs,
                    Notification::SpaceId,
                    Notification::Fields,
                    Notification::CreatedAt,
                ]);
                for row in chunk {
                    insert
                        .values(row.iter().cloned())
                        .map_err(|error| DbErr::Custom(error.to_string()))?;
                }
                tx.execute(&insert).await?;
            }
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

pub(super) async fn space_updates(
    db: &TestDatabase,
    account: Uuid,
    tenant: Uuid,
    space: Uuid,
) -> Result<Vec<InboxUpdate>> {
    let query = InboxQuery::builder()
        .account_id(account)
        .tenant_id(tenant)
        .space_id(space)
        .limit(300_u64)
        .build();
    Ok(list_inbox(db.database.connection(), &query).await?)
}

async fn update_ids(
    db: &TestDatabase,
    accounts: &[Uuid],
    tenant: Uuid,
    events: &[Uuid],
) -> Result<Vec<Uuid>> {
    let mut ids = Vec::new();
    for &account in accounts {
        ids.extend(
            list_inbox(db.database.connection(), &inbox_query(account, tenant, 10))
                .await?
                .into_iter()
                .filter(|update| events.contains(&update.event_id))
                .map(|update| update.id),
        );
    }
    Ok(ids)
}

async fn inbox_events(db: &TestDatabase, account: Uuid, tenant: Uuid) -> Result<Vec<Uuid>> {
    Ok(
        list_inbox(db.database.connection(), &inbox_query(account, tenant, 10))
            .await?
            .into_iter()
            .map(|update| update.event_id)
            .collect(),
    )
}

async fn intent_sources(db: &TestDatabase, account: Uuid) -> Result<Vec<String>> {
    Ok(list_deliveries(db.database.connection(), account)
        .await?
        .into_iter()
        .map(|intent| intent.source_key)
        .collect())
}

async fn codes(db: &TestDatabase, account: Uuid) -> Result<i64> {
    count(
        db,
        NotificationCode::Table,
        NotificationCode::AccountId,
        account,
    )
    .await
}

pub(super) async fn counters(db: &TestDatabase, account: Uuid) -> Result<i64> {
    count(
        db,
        NotificationCodeLength::Table,
        NotificationCodeLength::AccountId,
        account,
    )
    .await
}

async fn count(
    db: &TestDatabase,
    table: impl IntoIden,
    column: impl IntoIden,
    id: Uuid,
) -> Result<i64> {
    let query = Query::select()
        .expr(Expr::col(Asterisk).count())
        .from(table)
        .and_where(Expr::col(column).eq(id))
        .to_owned();
    let row = db
        .database
        .connection()
        .query_one(&query)
        .await?
        .context("a count returns one row")?;
    Ok(row.try_get_by_index(0)?)
}

async fn reads(db: &TestDatabase, account: Uuid) -> Result<i64> {
    count(
        db,
        Alias::new("notification_read"),
        Alias::new("account_id"),
        account,
    )
    .await
}

async fn code_holds(db: &TestDatabase, updates: &[Uuid]) -> Result<Vec<(bool, DateTime<Utc>)>> {
    let query = Query::select()
        .columns([
            NotificationCode::AwaitingDisappearance,
            NotificationCode::HeldUntil,
        ])
        .from(NotificationCode::Table)
        .and_where(Expr::col(NotificationCode::NotificationId).is_in(updates.iter().copied()))
        .to_owned();
    db.database
        .connection()
        .query_all(&query)
        .await?
        .iter()
        .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
        .collect()
}

async fn awaiting(db: &TestDatabase, updates: &[Uuid]) -> Result<Vec<bool>> {
    Ok(code_holds(db, updates)
        .await?
        .into_iter()
        .map(|(awaiting, _)| awaiting)
        .collect())
}

async fn scoped_rows(
    db: &TestDatabase,
    tables: &[(&'static str, &'static str)],
    id: Uuid,
) -> Result<Vec<(&'static str, i64)>> {
    let mut rows = Vec::new();
    for &(table, column) in tables {
        rows.push((
            table,
            count(db, Alias::new(table), Alias::new(column), id).await?,
        ));
    }
    Ok(rows)
}

fn empty(rows: Vec<(&'static str, i64)>) -> Vec<&'static str> {
    rows.into_iter()
        .filter(|&(_, count)| count == 0)
        .map(|(table, _)| table)
        .collect()
}

/// Sweeps 100 days after the moments, so 90 days from disappearance outlasts each code's first 180-day hold.
async fn assert_held_from_sweep(
    db: &TestDatabase,
    bus: Arc<InProcessLiveBus>,
    updates: &[Uuid],
) -> Result<()> {
    let swept_at = AT.parse::<DateTime<Utc>>()? + TimeDelta::days(100);
    sweep(db, bus, swept_at, None).await?;
    let held_until = swept_at + TimeDelta::days(90);
    let holds = code_holds(db, updates).await?;
    assert_eq!(
        holds.len(),
        updates.len(),
        "a purged update's code stays reserved through the sweep"
    );
    for (awaiting, until) in holds {
        assert!(
            !awaiting && (until - held_until).abs() <= TimeDelta::seconds(60),
            "retention holds a purged update's code for 90 days from its disappearance"
        );
    }
    Ok(())
}

#[tokio::test]
async fn space_purge_removes_thousand_updates_and_read_marks_in_one_step() -> Result<()> {
    with_database(async |db| {
        let (base, directory) = fan_out(1)?;
        let tenant = base.tenant_id.context("missing tenant")?;
        seed_directory(db, Some(tenant), &directory).await?;
        let space = Uuid::now_v7();
        let events: Vec<_> = (0..1_000).map(|_| in_space(&base, space)).collect();
        for batch in events.chunks(100) {
            project(db, &directory, batch).await?;
        }
        let account = Uuid::from_u128(1);
        let ids: Vec<_> = events
            .iter()
            .map(|event| update_id(event, account, NOTICE))
            .collect();
        let bus = Arc::new(InProcessLiveBus::new(100));
        mark_read(&db.database, &*bus, account, &ids).await?;
        let query = inbox_query(account, tenant, 1_000);
        assert_eq!(
            list_inbox(db.database.connection(), &query).await?.len(),
            1_000
        );
        let scope = Scope::builder().kind(ScopeKind::Space).id(space).build();
        let function = purges(bus)
            .into_iter()
            .find(|f| f.name() == PURGE && f.scope_kind() == ScopeKind::Space)
            .context("space purge")?;
        let request = PurgeRequest {
            scope: &scope,
            step_rows: 1_000,
            from: None,
            to: None,
            class: PurgeClass::Day,
            part: None,
        };
        db.database
            .write(async |tx| function.purge(tx, &request).await)
            .await?;
        assert_eq!(list_inbox(db.database.connection(), &query).await?.len(), 0);
        Ok(())
    })
    .await
}
