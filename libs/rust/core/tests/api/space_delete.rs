use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    AgentStorage, AllowAll, Allowance, ChangeConsumer, Entitlements, EntitlementsCapabilities,
    Event, EventLog, EventWake, FreedBytes, Limit, LimitSubject, LinkAddress, NewAgentFileLink,
    NewGoal, NewGoalCheck, NewKnowledgeEntry, NewSpace, PersonStorage, Preview, Refusal,
    RefusalKind, SPACE_DELETED, Space, SpaceAccessError, SpaceChanges, SpaceError, SpaceHoldScope,
    SpaceInputError, StorageOrigin, StorageTotals, StoreAsk, WriteAsk, WriteOperation,
    archive_space, change_space, create_knowledge_entry, create_space_as_owner, delete_space,
    get_personal_context, link_agent_file, list_namespace_tasks, read_space, read_space_link,
    read_task, restore_space, set_goal, space_storage_in,
};
use lorebay_storage::{ErasureRecord, reapply_journal};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction, TransactionTrait};
use uuid::Uuid;

use crate::agent_file_stores::support::{put, report, start};
use crate::helpers::{
    Fixture, Gates, JournalingBlobStore, SPACE, TestCallerResolver, org_member, page, target, uid,
    wait_for_events, with_blob_stores, with_postgres, with_sqlite,
};
use crate::space_hold::hold_for_review;

#[tokio::test]
async fn delete_space_returns_not_archived_for_active_space() {
    databases(async |f| {
        f.space().await;
        let error = delete_space(&f.state, &f.person, SPACE, true, Some("Team"))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "space.not_archived");
        let space = read_space(&f.state, &f.person, SPACE).await.unwrap();
        assert_eq!(space.state, "active");
        assert!(f.personal_context_erasure.entries().is_empty());
    })
    .await;
}

#[tokio::test]
async fn delete_space_returns_input_error_when_name_differs() {
    databases(async |f| {
        f.space().await;
        let space = archive(f).await;
        let asks = Arc::new(DeleteAsks::default());
        let state = deletion_state(f, asks.clone(), Vec::new());
        assert!(matches!(
            delete_space(&state, &f.person, SPACE, false, None).await,
            Err(SpaceError::DeleteConfirm(_))
        ));
        assert!(matches!(
            delete_space(&state, &f.person, SPACE, true, Some("Team ")).await,
            Err(SpaceError::Input(SpaceInputError::NameMismatch))
        ));
        assert!(asks.spaces.lock().unwrap().is_empty());
        assert!(f.personal_context_erasure.entries().is_empty());
        let remaining = read_space(&state, &f.person, SPACE).await.unwrap();
        assert_eq!(remaining.id, space.id);
        assert!(deleted_events(f, 0).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn delete_space_deletes_archived_space_and_answers_generic_after() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Remove with the space").await;
        let changes = SpaceChanges::new(None, None, Some("renamed".into()), None, None).unwrap();
        let space = f
            .state
            .run_write(async |write| change_space(write, &f.person, SPACE, changes).await)
            .await
            .unwrap();
        let link = space.short_link.as_deref().unwrap();
        let token = link.rsplit('/').next().unwrap();
        read_space_link(&f.state, &f.person, token).await.unwrap();
        let resolver = Arc::new(TestCallerResolver::default());
        let (reader, _) =
            org_member(&f.state, &resolver, &f.person, "reader", &[&space.slug]).await;
        let reader_state = f.state_with(Gates {
            caller: Some(resolver),
            ..Gates::default()
        });
        get_personal_context(&reader_state, &reader, &space.id)
            .await
            .unwrap();
        archive_space(&f.state, &f.person, &space.id, true)
            .await
            .unwrap();
        hold_for_review(
            &f.state,
            &f.person.tenant_id,
            SpaceHoldScope::Space(uid(&space.id)),
        )
        .await
        .unwrap();

        let deleted = delete_space(&f.state, &f.person, &space.slug, true, Some("Team")).await;
        assert_eq!(deleted.unwrap(), uid(&space.id));

        for reference in [&space.id, &space.slug, SPACE] {
            let reply = read_space(&f.state, &f.person, reference).await;
            missing(reply.unwrap_err());
        }
        let link = read_space_link(&f.state, &f.person, token).await;
        missing(link.unwrap_err());
        let task_read = read_task(&f.state, &f.person, &space.id, &task.key, None).await;
        assert_eq!(task_read.unwrap_err().code(), "space.not_found");
        let context = get_personal_context(&reader_state, &reader, &space.id).await;
        assert_eq!(context.unwrap_err().code(), "not_found.generic");
        let listed = list_namespace_tasks(&f.state, &f.person, page())
            .await
            .unwrap();
        assert!(listed.items.iter().all(|row| row.space.id != space.id));
        let replacement = NewSpace::new("Renamed".into(), None).unwrap();
        let replacement = create_space_as_owner(&f.state, &f.person, replacement)
            .await
            .unwrap();
        assert_eq!(replacement.slug, space.slug);
        assert_ne!(replacement.id, space.id);
    })
    .await;
}

#[tokio::test]
async fn delete_space_passes_storage_split_to_in_write_consumer_only() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Store evidence").await;
        let file = start(store, &f.state, &task, 4).await.unwrap();
        put(store, &task, &file, 0, b"data".to_vec()).await.unwrap();
        report(store, &f.state, &task, &file, 4).await.unwrap();
        let space = archive(f).await;
        let consumer = Arc::new(Settlement::default());
        let state = deletion_state(f, Arc::new(DeleteAsks::default()), vec![consumer.clone()]);
        delete_space(&state, &f.person, SPACE, true, Some("Team"))
            .await
            .unwrap();

        let person_id = uid(f.person.person_id());
        assert_eq!(
            consumer.totals.lock().unwrap().as_slice(),
            &[StorageTotals {
                held_bytes: 4,
                by_person: vec![PersonStorage {
                    person_id,
                    held_bytes: 4
                }],
                by_agent: vec![AgentStorage {
                    person_id,
                    agent_id: f.agent.agent_id().unwrap(),
                    held_bytes: 4
                }],
            }]
        );
        let events = deleted_events(f, 1).await;
        assert_eq!(events[0].refs.space_id, Some(uid(&space.id)));
        assert!(events[0].deleted_space.is_none());
    })
    .await;
}

#[tokio::test]
async fn delete_space_refuses_non_owner() {
    databases(async |f| {
        f.space().await;
        let resolver = TestCallerResolver::default();
        let (member, _) = org_member(&f.state, &resolver, &f.person, "member", &[SPACE]).await;
        archive(f).await;
        let asks = Arc::new(DeleteAsks::default());
        let state = deletion_state(f, asks.clone(), Vec::new());
        let error = delete_space(&state, &member, SPACE, true, Some("Team"))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "access.role_not_allowed");
        assert!(asks.spaces.lock().unwrap().is_empty());
        let space = read_space(&state, &member, SPACE).await.unwrap();
        assert_eq!(space.state, "archived");
        assert!(deleted_events(f, 0).await.is_empty());
    })
    .await;
}

#[tokio::test]
async fn delete_space_preview_counts_match_space_contents() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Count the task").await;
        f.state
            .run_write(async |write| {
                let input = NewAgentFileLink::builder()
                    .address(LinkAddress::try_from("https://example.com/notes".to_owned()).unwrap())
                    .build();
                link_agent_file(write, &f.agent, target(&task), input).await
            })
            .await
            .unwrap();
        seed_goal_and_knowledge(f).await;
        archive(f).await;
        let Err(SpaceError::DeleteConfirm(preview)) =
            delete_space(&f.state, &f.person, SPACE, false, None).await
        else {
            panic!("The caller must receive the preview without a deletion");
        };
        let counts = [
            preview.goals,
            preview.tasks,
            preview.knowledge_entries,
            preview.files,
        ];
        assert_eq!(counts, [1; 4]);
        let space = read_space(&f.state, &f.person, SPACE).await.unwrap();
        assert_eq!(space.state, "archived");
    })
    .await;
}

#[tokio::test]
async fn delete_space_records_one_event_and_denies_reads_and_writes_at_once() {
    databases(async |f| {
        f.space().await;
        let space = archive(f).await;
        let refusing = Arc::new(DeleteAsks {
            refuse: true,
            ..DeleteAsks::default()
        });
        let refused = deletion_state(f, refusing, Vec::new());
        let reply = delete_space(&refused, &f.person, SPACE, true, Some("Team")).await;
        assert_eq!(reply.unwrap_err().code(), "access.role_not_allowed");
        assert!(f.personal_context_erasure.entries().is_empty());
        assert!(deleted_events(f, 0).await.is_empty());

        let asks = Arc::new(DeleteAsks::default());
        let state = deletion_state(f, asks.clone(), Vec::new());
        delete_space(&state, &f.person, SPACE, true, Some("Team"))
            .await
            .unwrap();

        assert_eq!(asks.spaces.lock().unwrap().as_slice(), &[space.id.as_str()]);
        let repeat = delete_space(&state, &f.person, SPACE, true, Some("Team")).await;
        missing(repeat.unwrap_err());
        missing(read_space(&state, &f.person, &space.id).await.unwrap_err());
        missing(
            restore_space(&state, &f.person, &space.id)
                .await
                .unwrap_err(),
        );
        let events = deleted_events(f, 1).await;
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].operation, "DeleteSpace");
        assert_eq!(events[0].refs.space_id, Some(uid(&space.id)));
    })
    .await;
}

#[tokio::test]
async fn delete_space_replay_ends_access_again() {
    databases(async |f| {
        let blobs = Arc::new(JournalingBlobStore::default());
        f.personal_context_erasure
            .attach_journal(f.runtime.clone(), blobs.clone());
        f.space().await;
        let space = archive(f).await;
        delete_space(&f.state, &f.person, SPACE, true, Some("Team"))
            .await
            .unwrap();
        let entries = f.personal_context_erasure.entries();
        assert_eq!(entries.len(), 1);
        restore_before_deletion(f, &space, &entries[0]).await;
        assert!(read_space(&f.state, &f.person, SPACE).await.is_ok());

        assert_eq!(
            reapply_journal(&f.runtime, blobs.as_ref(), &f.registry)
                .await
                .unwrap(),
            1
        );

        missing(read_space(&f.state, &f.person, SPACE).await.unwrap_err());
        let new = NewSpace::new("Team".into(), None).unwrap();
        let new = create_space_as_owner(&f.state, &f.person, new)
            .await
            .unwrap();
        assert_eq!(new.slug, space.slug);
        let tx = f.database.begin().await.unwrap();
        let role = lorebay_core::read_role(&tx, f.person.person_id(), &space.id)
            .await
            .unwrap();
        assert!(role.is_none());
    })
    .await;
}

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(async |f| run(f).await).await;
}

async fn archive(f: &Fixture) -> Space {
    archive_space(&f.state, &f.person, SPACE, true)
        .await
        .unwrap()
}

fn missing(error: SpaceError) {
    assert!(
        matches!(error, SpaceError::Access(SpaceAccessError::NotFound)),
        "{error:?}"
    );
}

async fn deleted_events(f: &Fixture, minimum: usize) -> Vec<Event> {
    wait_for_events(&f.database, minimum, |event| {
        event.kind == SPACE_DELETED.name
    })
    .await
    .unwrap()
    .into_iter()
    .filter(|event| event.kind == SPACE_DELETED.name)
    .collect()
}

async fn seed_goal_and_knowledge(f: &Fixture) {
    let goal = NewGoal {
        title: "Ship the release".into(),
        outcome: "The team can use the release".into(),
        constraints: None,
        due: "2099-12-31".into(),
        cadence: None,
        budget: None,
        gates: Vec::new(),
        checks: vec![NewGoalCheck {
            wording: Some("The release is usable".into()),
            evidence_needed: Some(String::new()),
            kind: None,
            target: None,
            decider: None,
        }],
    };
    f.state
        .run_write(async |write| set_goal(write, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    let entry = NewKnowledgeEntry::new(
        "Release notes".into(),
        None,
        "Handoff".into(),
        "Review the changes.".into(),
    )
    .unwrap();
    f.state
        .run_write(async |write| create_knowledge_entry(write, &f.person, SPACE, entry).await)
        .await
        .unwrap();
}

async fn restore_before_deletion(f: &Fixture, space: &Space, erasure: &ErasureRecord) {
    f.runtime
        .write(async |tx| {
            for (table, column, value) in [
                ("purge_rows", "tombstone_id", erasure.tombstone_ids[0]),
                ("erasure_tombstones", "id", erasure.tombstone_ids[0]),
                ("erasure_entries", "id", erasure.entry_id),
            ] {
                tx.execute(
                    &Query::delete()
                        .from_table(Alias::new(table))
                        .and_where(Expr::col(Alias::new(column)).eq(value))
                        .to_owned(),
                )
                .await?;
            }
            tx.execute(
                &Query::update()
                    .table(Alias::new("member"))
                    .values([
                        (Alias::new("state"), Expr::val("active")),
                        (
                            Alias::new("removed_at"),
                            Expr::val(Option::<DateTime<Utc>>::None),
                        ),
                    ])
                    .and_where(Expr::col(Alias::new("space_id")).eq(uid(&space.id)))
                    .and_where(Expr::col(Alias::new("account_id")).eq(uid(f.person.person_id())))
                    .and_where(Expr::col(Alias::new("agent_id")).is_null())
                    .to_owned(),
            )
            .await?;
            let now = DateTime::from_timestamp_millis(space.created_at).unwrap();
            tx.execute(
                &Query::insert()
                    .into_table(Alias::new("space_slug"))
                    .columns(
                        ["tenant_id", "slug", "space_id", "created_at", "updated_at"]
                            .map(Alias::new),
                    )
                    .values_panic([
                        Expr::val(uid(&f.person.tenant_id)),
                        Expr::val(space.slug.clone()),
                        Expr::val(uid(&space.id)),
                        Expr::val(now),
                        Expr::val(now),
                    ])
                    .to_owned(),
            )
            .await?;
            Ok::<_, sea_orm::DbErr>(())
        })
        .await
        .unwrap();
}

fn deletion_state(
    f: &Fixture,
    entitlements: Arc<DeleteAsks>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
) -> lorebay_core::LibraryState {
    f.state_with(Gates {
        entitlements: Some(entitlements),
        events: Some(EventLog::new(consumers, EventWake::default())),
        personal_context_erasure: Some(f.personal_context_erasure.clone()),
        ..Gates::default()
    })
}

#[derive(Default)]
struct DeleteAsks {
    spaces: Mutex<Vec<String>>,
    refuse: bool,
}

impl Entitlements for DeleteAsks {
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        Box::pin(async move {
            let space = ask.space_id.unwrap();
            let caller = ask.caller.unwrap();
            space_storage_in(tx, &caller.tenant_id, space).await?;
            self.spaces.lock().unwrap().push(space.to_owned());
            Ok(if self.refuse {
                Allowance::Refused(Refusal {
                    code: "access.role_not_allowed",
                    kind: RefusalKind::Rule,
                    sentence: "Space deletions are paused.".into(),
                    members: Default::default(),
                })
            } else {
                Allowance::Allowed
            })
        })
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            operations: &[WriteOperation::DeleteSpace],
            ..AllowAll.capabilities()
        }
    }

    fn audit_enabled<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        AllowAll.audit_enabled(db, tenant, at)
    }

    fn limits<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Vec<Limit>>> {
        AllowAll.limits(db, subject)
    }

    fn preview<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Preview>> {
        AllowAll.preview(db, ask)
    }

    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        AllowAll.check_store(tx, store)
    }

    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        AllowAll.settle_store(tx, id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        AllowAll.free_bytes(tx, freed, origin)
    }
}

#[derive(Default)]
struct Settlement {
    totals: Mutex<Vec<StorageTotals>>,
}

impl ChangeConsumer for Settlement {
    fn name(&self) -> &str {
        "space_settlement"
    }

    fn in_write<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            for event in events
                .iter()
                .filter(|event| event.kind == SPACE_DELETED.name)
            {
                let tenant = event.tenant_id.unwrap().to_string();
                let space = event.refs.space_id.unwrap().to_string();
                assert!(matches!(
                    space_storage_in(tx, &tenant, &space).await,
                    Err(SpaceAccessError::NotFound)
                ));
                assert!(
                    serde_json::to_value(event)
                        .unwrap()
                        .get("deleted_space")
                        .is_none()
                );
                self.totals
                    .lock()
                    .unwrap()
                    .push(event.deleted_space.clone().unwrap());
            }
            Ok(())
        })
    }
}
