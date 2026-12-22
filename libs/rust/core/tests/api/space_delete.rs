use std::sync::{Arc, Mutex};

use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    AgentIdentity, AgentListFactsRequest, AgentStorage, Caller, ChangeConsumer, Entitlements,
    Event, EventLog, EventWake, LibraryState, LinkAddress, NewAgentFileLink, NewKnowledgeEntry,
    NewSpace, PersonStorage, SPACE_DELETED, Space, SpaceAccessError, SpaceChanges, SpaceError,
    SpaceHoldScope, SpaceInputError, StorageTotals, TaskAccessError, TaskError, TaskTarget,
    archive_space, change_space, claim_task, create_knowledge_entry, create_space_as_owner,
    decide_agent_join, delete_space, get_personal_context, link_agent_file, list_namespace_tasks,
    load_agent_list_facts, read_agent_admissions, read_space, read_space_link, read_task,
    remove_agent, restore_space, set_goal, space_storage_in,
};
use lorebay_storage::{ErasureCause, ErasureRecord, Scope, ScopeKind, reapply_journal};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use uuid::Uuid;

use crate::agent_file_stores::erase_storage_scope;
use crate::agent_file_stores::support::{put, report, start};
use crate::goals::input as goal_terms;
use crate::helpers::{
    Fixture, Gates, JournalingBlobStore, SPACE, TestCallerResolver, org_member, page, target, uid,
    wait_for_events, with_blob_stores, with_postgres, with_sqlite,
};
use crate::space_hold::hold_for_review;
use crate::tenants::observe_space_deletion;

#[tokio::test]
async fn delete_space_returns_not_archived_for_active_space() {
    databases(async |f| {
        f.space().await;
        let error = delete_team(&f.state, &f.person).await.unwrap_err();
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
        let asks = Arc::new(Mutex::new(Vec::new()));
        let state = deletion_state(f, Some(observe_space_deletion(&asks, false)), Vec::new());
        assert!(matches!(
            delete_space(&state, &f.person, SPACE, false, None).await,
            Err(SpaceError::DeleteConfirm(_))
        ));
        assert!(matches!(
            delete_space(&state, &f.person, SPACE, true, Some("Team ")).await,
            Err(SpaceError::Input(SpaceInputError::NameMismatch))
        ));
        assert!(asks.lock().unwrap().is_empty());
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
        let changes =
            SpaceChanges::new(None, None, Some("renamed".into()), Some(true), None).unwrap();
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
        let live = create_named_space(f, "Live").await;
        let declined = prepare_agent_history(f, &space, &live).await;
        archive_for_review(f, &space.id).await;

        let deleted = delete_space(&f.state, &f.person, &space.slug, true, Some("Team")).await;
        assert_eq!(deleted.unwrap(), uid(&space.id));

        for reference in [&space.id, &space.slug, SPACE] {
            missing(
                read_space(&f.state, &f.person, reference)
                    .await
                    .unwrap_err(),
            );
        }
        missing(
            read_space_link(&f.state, &f.person, token)
                .await
                .unwrap_err(),
        );
        let task_read = read_task(&f.state, &f.person, &space.id, &task.key, None).await;
        assert_eq!(task_read.unwrap_err().code(), "space.not_found");
        let context = get_personal_context(&reader_state, &reader, &space.id).await;
        assert_eq!(context.unwrap_err().code(), "not_found.generic");
        let listed = list_namespace_tasks(&f.state, &f.person, page())
            .await
            .unwrap();
        assert!(listed.items.iter().all(|row| row.space.id != space.id));
        assert_agent_access(f, [&declined, &f.agent], &live, task.task_id.expose()).await;
        let replacement = create_named_space(f, "Renamed").await;
        assert_eq!(replacement.slug, space.slug);
        assert_ne!(replacement.id, space.id);
    })
    .await;
}

async fn archive_for_review(f: &Fixture, space: &str) {
    let (state, owner) = (&f.state, &f.person);
    archive_space(state, owner, space, true).await.unwrap();
    let scope = SpaceHoldScope::Space(uid(space));
    hold_for_review(state, &owner.tenant_id, scope)
        .await
        .unwrap();
}

async fn prepare_agent_history(f: &Fixture, deleted: &Space, live: &Space) -> Caller {
    let declined = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Declined".into(),
        }),
        ..f.agent.clone()
    };
    f.join_agent(&declined, &deleted.id).await;
    let agent_id = declined.agent().unwrap();
    let pending = read_agent_admissions(&f.state, &declined, agent_id)
        .await
        .unwrap();
    let request = pending[0].request.as_deref().unwrap();
    let answer = decide_agent_join(&f.state, &f.person, request, false)
        .await
        .unwrap();
    assert_eq!(answer.state, "declined");
    let removed = f.agent.agent().unwrap();
    remove_agent(&f.state, &f.person, &deleted.id, removed, true)
        .await
        .unwrap();
    for agent in [&declined, &f.agent] {
        f.join_agent(agent, &live.id).await;
    }
    declined
}

async fn assert_agent_access(f: &Fixture, agents: [&Caller; 2], live: &Space, task_id: &str) {
    let target = TaskTarget {
        path_space: None,
        task_id,
    };
    for agent in agents {
        let result = f
            .state
            .run_write(async |write| claim_task(write, agent, target).await)
            .await;
        let error = result.unwrap_err();
        assert!(matches!(
            error,
            TaskError::Access(TaskAccessError::NotFound)
        ));
        let id = agent.agent().unwrap();
        let admissions = read_agent_admissions(&f.state, agent, id).await.unwrap();
        assert_eq!(admissions.len(), 1);
        assert_eq!(admissions[0].space_id, live.id);
        let reply = read_space(&f.state, agent, &live.id).await.unwrap();
        assert_eq!(reply.name, live.name);
    }
    let ids = agents.map(|agent| agent.agent_id().unwrap());
    let request = AgentListFactsRequest {
        agent_ids: ids.to_vec(),
        include_resolved_requests: true,
        ..Default::default()
    };
    let (_, facts) = load_agent_list_facts(&f.state, &f.person, async |_| {
        Ok::<_, anyhow::Error>(((), request))
    })
    .await
    .unwrap();
    for id in ids {
        assert_eq!(facts.agents[&id].tasks.last_ended_at, None);
    }
    let resolved = facts.resolved_requests.unwrap();
    assert!(resolved.items.is_empty());
    assert_eq!(resolved.private_spaces, Some(0));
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
        let state = deletion_state(f, None, vec![consumer.clone()]);
        delete_team(&state, &f.person).await.unwrap();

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
        let asks = Arc::new(Mutex::new(Vec::new()));
        let state = deletion_state(f, Some(observe_space_deletion(&asks, false)), Vec::new());
        let error = delete_team(&state, &member).await.unwrap_err();
        assert_eq!(error.code(), "access.role_not_allowed");
        assert!(asks.lock().unwrap().is_empty());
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
        let counts = (
            preview.goals,
            preview.tasks,
            preview.knowledge_entries,
            preview.files,
        );
        assert_eq!(counts, (1, 1, 1, 1));
        assert_eq!(
            read_space(&f.state, &f.person, SPACE).await.unwrap().state,
            "archived"
        );
    })
    .await;
}

#[tokio::test]
async fn delete_space_records_one_event_and_denies_reads_and_writes_at_once() {
    databases(async |f| {
        f.space().await;
        let space = archive(f).await;
        let rejected = Arc::new(Mutex::new(Vec::new()));
        let refused = deletion_state(f, Some(observe_space_deletion(&rejected, true)), Vec::new());
        let reply = delete_team(&refused, &f.person).await;
        assert_eq!(reply.unwrap_err().code(), "access.role_not_allowed");
        assert!(f.personal_context_erasure.entries().is_empty());
        assert!(deleted_events(f, 0).await.is_empty());

        let asks = Arc::new(Mutex::new(Vec::new()));
        let state = deletion_state(f, Some(observe_space_deletion(&asks, false)), Vec::new());
        delete_team(&state, &f.person).await.unwrap();

        assert_eq!(asks.lock().unwrap().as_slice(), &[space.id.as_str()]);
        let repeat = delete_team(&state, &f.person).await;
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
        delete_team(&f.state, &f.person).await.unwrap();
        let entries = f.personal_context_erasure.entries();
        assert_eq!(entries.len(), 1);
        restore_before_deletion(f, &space, &entries[0]).await;
        assert!(read_space(&f.state, &f.person, SPACE).await.is_ok());
        assert_restored_rows(f, &space.id, 1).await;

        assert_eq!(
            reapply_journal(&f.runtime, blobs.as_ref(), &f.registry)
                .await
                .unwrap(),
            1
        );

        missing(read_space(&f.state, &f.person, SPACE).await.unwrap_err());
        assert_restored_rows(f, &space.id, 0).await;
        let new = create_named_space(f, "Team").await;
        assert_eq!(new.slug, space.slug);
    })
    .await;
}

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(async |f| run(f).await).await;
}

async fn delete_team(state: &LibraryState, caller: &Caller) -> Result<Uuid, SpaceError> {
    delete_space(state, caller, SPACE, true, Some("Team")).await
}

async fn create_named_space(f: &Fixture, name: &str) -> Space {
    let input = NewSpace::new(name.into(), None).unwrap();
    create_space_as_owner(&f.state, &f.person, input)
        .await
        .unwrap()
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
    let deleted = |event: &Event| event.kind == SPACE_DELETED.name;
    wait_for_events(&f.database, minimum, deleted)
        .await
        .unwrap()
        .into_iter()
        .filter(deleted)
        .collect()
}

async fn seed_goal_and_knowledge(f: &Fixture) {
    let goal = f
        .state
        .run_write(async |write| set_goal(write, &f.person, SPACE, goal_terms()).await)
        .await
        .unwrap();
    let tx = f.database.begin().await.unwrap();
    let scope = Scope {
        kind: ScopeKind::Record,
        id: goal.id,
    };
    erase_storage_scope(&tx, scope, &f.person.tenant_id, ErasureCause::Removal).await;
    tx.commit().await.unwrap();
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
                    .and_where(Expr::col(Alias::new("agent_id")).is_null())
                    .to_owned(),
            )
            .await?;
            restore_slug_and_notices(f, tx, space).await
        })
        .await
        .unwrap();
}

async fn restore_slug_and_notices(
    f: &Fixture,
    tx: &DatabaseTransaction,
    space: &Space,
) -> Result<(), sea_orm::DbErr> {
    let now = DateTime::from_timestamp_millis(space.created_at).unwrap();
    let agent = f.agent.agent_id().unwrap();
    for (table, fields) in [
        (
            "space_slug",
            vec![
                ("slug", Expr::val(space.slug.as_str())),
                ("created_at", Expr::val(now)),
                ("updated_at", Expr::val(now)),
            ],
        ),
        (
            "agent_arrival",
            vec![
                ("id", Expr::val(agent)),
                ("agent_id", Expr::val(agent)),
                ("seq", Expr::val(1_i64)),
                ("kind", Expr::val("cancellation")),
                ("route", Expr::val("agent")),
                ("created_at", Expr::val(now)),
            ],
        ),
        (
            "agent_departure_notice",
            vec![
                ("space_name", Expr::val(space.name.as_str())),
                ("agent_id", Expr::val(agent)),
                ("agent_name", Expr::val("Agent")),
                ("sponsor_name", Expr::val("Sponsor")),
                ("cause", Expr::val("agent_removed")),
                ("occurred_at", Expr::val(now)),
            ],
        ),
    ] {
        let identity = [
            ("tenant_id", Expr::val(uid(&f.person.tenant_id))),
            ("space_id", Expr::val(uid(&space.id))),
        ];
        let (columns, values): (Vec<_>, Vec<_>) = fields.into_iter().chain(identity).unzip();
        let mut insert = Query::insert();
        insert
            .into_table(Alias::new(table))
            .columns(columns.into_iter().map(Alias::new));
        tx.execute(insert.values_panic(values)).await?;
    }
    Ok(())
}

async fn assert_restored_rows(f: &Fixture, space: &str, expected: usize) {
    for table in ["member", "agent_arrival", "agent_departure_notice"] {
        let mut query = Query::select();
        query
            .expr(Expr::val(1))
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new("space_id")).eq(uid(space)));
        if table == "member" {
            query.and_where(Expr::col(Alias::new("state")).eq("active"));
        }
        let rows = f.database.query_all(&query).await.unwrap();
        assert_eq!(rows.len(), expected, "{table}");
    }
}

fn deletion_state(
    f: &Fixture,
    entitlements: Option<Arc<dyn Entitlements>>,
    consumers: Vec<Arc<dyn ChangeConsumer>>,
) -> lorebay_core::LibraryState {
    f.state_with(Gates {
        entitlements,
        events: Some(EventLog::new(consumers, EventWake::default())),
        personal_context_erasure: Some(f.personal_context_erasure.clone()),
        ..Gates::default()
    })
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
