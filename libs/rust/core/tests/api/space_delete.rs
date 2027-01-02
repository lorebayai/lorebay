use crate::helpers;
use lorebay_core::SpaceInputError;
use lorebay_core::{AgentStorage, PersonStorage, StorageTotals};
use std::iter::once;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, FixedOffset, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentFileName, AgentIdentity, AgentListFactsRequest, Caller, ChangeConsumer,
    CreatedTask, DecisionInput, Entitlements, Event, EventLog, EventWake, GoalChanges, GoalDrop,
    GoalHealthValue, GoalVerdict, KnowledgeMarkTarget, KnowledgeTarget, KnowledgeWriteOutcome,
    LibraryState, LinkAddress, NewAgentFile, NewAgentFileLink, NewAgentFileStore, NewFinding,
    NewGoalUpdate, NewKnowledgeEntry, NewLinkCapture, NewPlanItem, NewPlanMilestone,
    NewPlanRevision, NewRound, NewRoundFinding, NewRoundFound, NewRoundUsed, NewSpace, NewTask,
    PersonDetails, PersonRequestContent, PersonRequestRevision, PersonRequestSource, PursuitTarget,
    RecordedPlanRevision, RequestAnswer, SPACE_DELETED, Space, SpaceAccessError, SpaceChanges,
    SpaceError, SpaceHoldScope, SpaceRole, TaskAccessError, TaskEnding, TaskError, TaskFinishInput,
    TaskResultDraft, TaskResultInput, TaskTarget, TenantKind, add_finding, add_goal_update,
    add_person, add_round, add_space_member, answer_request, ask_question, change_goal,
    change_space, change_space_template, claim_task, create_knowledge_entry, create_space_as_owner,
    create_task, decide_agent_join, delete_space, drop_goal, finish_task, get_personal_context,
    join_goal, link_agent_file, list_namespace_tasks, load_agent_list_facts,
    mark_knowledge_up_to_date, parse_link_status_at, plan_task, pursue_goal, read_agent_admissions,
    read_person_request, read_plan_revision, read_space, read_space_link, read_task, remove_agent,
    revise_person_request, revise_plan, set_goal, start_agent_file_store, submit_person_request,
};
use lorebay_core::{
    FILE_BYTES_FREED, FileSettings, applied_position, change_index_consumer, file_purge_functions,
    log_jobs, parked_events, previews_consumer, register_positions,
};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    DeletionLate, ErasureCause, ErasureRecord, ErasureRegistry, PurgeClass, PurgeFunction,
    PurgeRequest, Root, Scope, ScopeKind, reapply_journal,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait, Value};
use serde_json::json;
use uuid::Uuid;

use crate::agent_file_stores::support::{
    StoreFixture, StoresRecorded, bytes, create_receipts, download, put, report, start,
    storage_receipts,
};
use crate::agent_file_stores::{
    erase_storage_scope, finish_with_deliverables, run_jobs, uploaded_as,
};
use crate::catch_up::Hints;
use crate::events::{WAIT, eventually};
use crate::goals::input as goal_terms;
use crate::helpers::{
    Fixture, Gates, JournalingBlobStore, Pc, SPACE, TestCallerResolver, add_test_comment,
    change_space_member_role, new_task_in_space, org_member, page, target, title, uid,
    wait_for_events, with_local_blob_stores, with_postgres, with_sqlite,
};
use crate::personal_context::Harness as ContextHarness;
use crate::pins::create_entry;
use crate::space_hold::hold_for_review;
use crate::task_claims::StepClock;
use crate::task_outline::{checkpoint, plan_child};
use crate::tenants::observe_space_deletion;

const GROUPED_WITHIN: Duration = Duration::from_secs(30 * 60);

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
async fn delete_space_deletes_archived_space_and_answers_generic_after() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Remove with the space").await;
        let space = require_agent_approval(f, Some("renamed".into())).await;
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
    helpers::archive_space_confirmed(state, owner, space)
        .await
        .unwrap();
    let scope = SpaceHoldScope::Space(uid(space));
    hold_for_review(state, &owner.tenant_id, scope)
        .await
        .unwrap();
}

async fn require_agent_approval(f: &Fixture, slug: Option<String>) -> Space {
    let changes = SpaceChanges::new(None, None, slug, Some(true), None).unwrap();
    f.state
        .run_write(async |write| change_space(write, &f.person, SPACE, changes).await)
        .await
        .unwrap()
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
    let (_, facts) = load_agent_list_facts(&f.state, &f.person, async |_, _| {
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
async fn space_purge_batches_files_and_home_rows_by_settings() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Store evidence").await;
        let versions = (TEST_FILE_PURGE_STEP_ROWS as usize) * 2 + 1;
        seed_file_versions(store, &task, versions).await;
        let port = Arc::new(StoresRecorded::durable());
        create_receipts(&f.database).await;
        let state = deletion_state(f, Some(port.clone()), Vec::new());
        let space = archive(f).await;
        let space_id = uid(&space.id);
        let (tenant, person) = (uid(&f.person.tenant_id), uid(f.person.person_id()));
        seed_home(f, &space.id, "live").await;
        insert_batch_overflow(f, (tenant, person), space_id).await;
        delete_team(&state, &f.person).await.unwrap();
        let scope = Scope {
            kind: ScopeKind::Space,
            id: space_id,
        };
        let files = file_purge_functions(port, f.state.events().clone())
            .into_iter()
            .find(|func| {
                func.scope_kind() == ScopeKind::Space && func.cause() == ErasureCause::Deletion
            })
            .unwrap();
        assert_batched_steps(&f.database, files.as_ref(), &scope, &[2, 4, 5], |db| {
            Box::pin(async move { storage_receipts(db).await.len() })
        })
        .await;
        let home = lorebay_core::home_purge_functions()
            .into_iter()
            .find(|func| {
                func.scope_kind() == ScopeKind::Space && func.cause() == ErasureCause::Deletion
            })
            .unwrap();
        assert_batched_steps(&f.database, home.as_ref(), &scope, &[2, 0], |db| {
            Box::pin(count_table_rows(db, "home_pin"))
        })
        .await;
        assert_eq!(count_table_rows(&f.database, "home_widget").await, 1);
    })
    .await;
}

#[tokio::test]
async fn delete_space_clears_space_rows_and_keeps_live_space() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        let consumers = [
            change_index_consumer(Arc::new(Hints::default()), [], GROUPED_WITHIN),
            previews_consumer(Vec::new(), FileSettings::default().largest_preview),
        ];
        register_positions(&store.runtime, &consumers)
            .await
            .unwrap();
        f.space().await;
        let task = f.task("Store evidence").await;
        seed_and_withdraw_suggestion(f, &task).await;
        seed_goal_and_knowledge(f).await;
        let live = create_named_space(f, "Live").await;
        f.join_agent(&f.agent, &live.id).await;
        let live_task = new_task_in_space(&f.state, &f.agent, &live.id, "Keep this evidence").await;
        let uploader = (&f.agent, live.id.as_str());
        let live_file = uploaded_as(store, uploader, &live_task, "retained.bin", b"live").await;
        let mut stored = seed_file_versions(store, &task, 1).await;
        let copy = seed_deleted_space_link_copy(store, &task).await;
        stored.push(copy);
        let port = Arc::new(StoresRecorded::durable());
        create_receipts(&f.database).await;
        let state = deletion_state(f, Some(port.clone()), Vec::new());
        let pending = seed_final_space_rows(store, &state, &task).await;
        let space = require_agent_approval(f, None).await;
        prepare_agent_history(f, &space, &live).await;
        seed_home(f, &space.id, &live.id).await;
        save_layout_and_card(f, &space.id).await;
        save_layout_and_card(f, &live.id).await;
        archive_for_review(f, &space.id).await;
        delete_team(&state, &f.person).await.unwrap();
        deleted_events(f, 1).await;

        purge_space_and_tenant(store, port, (&live_file, &live.id)).await;
        assert_space_purged(store, &space, stored, &pending, &live_file).await;
        drain_space_consumers(store, &consumers).await;
    })
    .await;
}

async fn seed_and_withdraw_suggestion(f: &Fixture, task: &CreatedTask) {
    let suggestions = f.state_with(Gates {
        surfaces: vec![lorebay_core::SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    let sent = suggestions
        .run_write(async |write| {
            lorebay_core::suggest_task(
                write,
                &f.person,
                target(task),
                lorebay_core::SuggestTaskInput::builder()
                    .words("Keep the rollout evidence")
                    .on(vec![
                        lorebay_core::SuggestionAnchorInput::builder()
                            .record(task.key.clone())
                            .build(),
                    ])
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    suggestions
        .run_write(async |write| {
            lorebay_core::withdraw_suggestion(
                write,
                &f.person,
                lorebay_core::SuggestionTarget {
                    path_space: None,
                    suggestion_id: &sent.id,
                },
            )
            .await
        })
        .await
        .unwrap();
}

async fn seed_file_versions(
    store: &StoreFixture,
    task: &lorebay_core::CreatedTask,
    count: usize,
) -> Vec<(String, u64)> {
    let f = &store.fixture;
    let rate_clock = Arc::new(StepClock::at(SystemTime::now()));
    let upload_state = f.state_with(Gates {
        rate_limits: Some(Arc::new(lorebay_http::MemoryRateLimitStore::new(
            rate_clock.clone(),
        ))),
        ..Gates::default()
    });
    let mut stored = Vec::new();
    for index in 0..count {
        let size = if index == 0 || index + 1 == count {
            4
        } else {
            0
        };
        let file = start(store, &upload_state, task, size).await.unwrap();
        if size > 0 {
            put(store, task, &file, 0, b"data".to_vec()).await.unwrap();
        }
        report(store, &upload_state, task, &file, size)
            .await
            .unwrap();
        stored.push((file.id, size));
        rate_clock.advance(lorebay_core::AGENT_WRITE_WINDOW.as_secs());
    }
    stored
}

async fn seed_deleted_space_link_copy(
    store: &StoreFixture,
    task: &lorebay_core::CreatedTask,
) -> (String, u64) {
    let f = &store.fixture;
    let file = NewAgentFile::builder()
        .file_name(AgentFileName::try_from("copy.txt".to_owned()).unwrap())
        .summary(Some("Copy".to_owned().try_into().unwrap()))
        .capture(true)
        .build();
    let started = f
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &store.streams,
                &f.agent,
                target(task),
                NewAgentFileStore { file, size: 4 },
            )
            .await
        })
        .await
        .unwrap();
    put(store, task, &started, 0, b"copy".to_vec())
        .await
        .unwrap();
    report(store, &f.state, task, &started, 4).await.unwrap();
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/purged".to_owned()).unwrap())
        .capture(Some(
            NewLinkCapture::builder()
                .file_id(started.file_id.clone())
                .taken_at(parse_link_status_at("2026-11-18T10:30:00Z").unwrap())
                .build(),
        ))
        .build();
    f.state
        .run_write(async |write| link_agent_file(write, &f.agent, target(task), link).await)
        .await
        .unwrap();
    (started.id, 4)
}

async fn assert_batched_steps(
    db: &sea_orm::DatabaseConnection,
    func: &dyn PurgeFunction,
    scope: &Scope,
    expected: &[usize],
    observe: impl Fn(&sea_orm::DatabaseConnection) -> BoxFuture<'_, usize>,
) {
    let mut cursor: Option<String> = None;
    let mut seen = Vec::new();
    let mut finished = false;
    for _ in 0..16 {
        let tx = db.begin().await.unwrap();
        let request = PurgeRequest {
            step_rows: u64::from(TEST_FILE_PURGE_STEP_ROWS),
            scope,
            from: cursor.as_deref(),
            to: None,
            class: PurgeClass::Day,
            part: None,
        };
        let step = func.purge(&tx, &request).await.unwrap();
        tx.commit().await.unwrap();
        if seen.len() < expected.len() {
            assert!(!step.done);
            seen.push(observe(db).await);
        }
        if step.done {
            finished = true;
            break;
        }
        let next = step.last_key.unwrap();
        assert!(cursor.as_ref().is_none_or(|prev| prev < &next));
        cursor = Some(next);
    }
    assert!(finished, "purge did not finish within 16 steps");
    assert_eq!(seen, expected);
}

async fn count_table_rows(db: &sea_orm::DatabaseConnection, table: &str) -> usize {
    let query = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new(table))
        .to_owned();
    db.query_all(&query).await.unwrap().len()
}

async fn seed_final_space_rows(
    store: &StoreFixture,
    state: &LibraryState,
    task: &lorebay_core::CreatedTask,
) -> lorebay_core::AgentFileStore {
    let f = &store.fixture;
    checkpoint(f, &f.state, task).await;
    plan_child(f, &f.state, task).await;
    finish_with_deliverables(f, task).await;
    add_test_comment(
        f,
        lorebay_core::CommentTarget {
            space: SPACE,
            record: lorebay_core::CommentRecordRef::Result(&task.key),
        },
    )
    .await;
    let unfinished = f.task("In progress at deletion").await;
    let pending = start(store, state, &unfinished, 4).await.unwrap();
    let request = submit_task_proposal(f, &unfinished, "Keep private").await;
    revise_once(f, &request.to_string()).await;
    plan_blocked_child(f, &unfinished, task).await;
    seed_goal_task_and_arrivals(f).await;
    seed_beaten_hold(f).await;
    seed_handoff_assignment(f).await;
    let h = ContextHarness::from(f, false);
    let pc = Pc(&h.state, SPACE);
    let context = pc.get(&h.person).await;
    let saved = pc.set(&h.person, &context.revision, "Notes").await.unwrap();
    pc.prop(&h.agent, &saved.revision, "More").await.unwrap();
    pending
}

async fn revise_once(f: &Fixture, request: &str) {
    let proposal = read_person_request(&f.state, &f.person, SPACE, request)
        .await
        .unwrap()
        .details
        .proposals
        .remove(0)
        .id;
    f.state
        .run_write(async |write| {
            let revision = PersonRequestRevision {
                goal: None,
                proposal_id: proposal,
                changes: None,
                rationale: None,
            };
            revise_person_request(write, &f.agent, SPACE, request, revision).await
        })
        .await
        .unwrap();
}

// The tables that hold one space's Display state.
const SPACE_DISPLAY_TABLES: [&str; 3] = [
    "space_layout",
    "space_setup_card_hide",
    "space_setup_card_dismiss",
];

// A widget and a pin hold the space's foreign keys, the Home holds the org's.
async fn seed_home(f: &Fixture, space: &str, live: &str) {
    let (home, space) = (Uuid::now_v7(), uid(space));
    let (tenant, person) = (uid(&f.person.tenant_id), uid(f.person.person_id()));
    let now = Utc::now().fixed_offset();
    let rows = [
        (
            "home_state",
            vec![
                ("id", home.into()),
                ("tenant_id", tenant.into()),
                ("person_id", person.into()),
                ("account_id", Uuid::now_v7().into()),
                ("revision", 1.into()),
                ("template", "balanced".into()),
                ("setup_line_hidden", false.into()),
                ("created_at", now.into()),
                ("updated_at", now.into()),
            ],
        ),
        (
            "home_widget",
            vec![
                ("id", Uuid::now_v7().into()),
                ("tenant_id", tenant.into()),
                ("home_id", home.into()),
                ("place", 0.into()),
                ("kind", "goals".into()),
                ("size", "m".into()),
                ("filters", json!({}).into()),
                ("from_space", space.into()),
                ("created_at", now.into()),
            ],
        ),
        (
            "home_pin",
            vec![
                ("id", Uuid::now_v7().into()),
                ("tenant_id", tenant.into()),
                ("home_id", home.into()),
                ("place", 0.into()),
                ("object_kind", "goal".into()),
                ("object_id", home.into()),
                ("space_id", space.into()),
                ("outer_id", home.into()),
                ("created_at", now.into()),
            ],
        ),
        view_choice_row(tenant, person, now),
        connect_tool_row((tenant, person), Uuid::now_v7(), now),
    ];
    let filtered = [json!([space.to_string(), live]), json!([space.to_string()])];
    let filtered = (1..).zip(filtered).map(|(place, spaces)| {
        let row = filtered_widget((tenant, home), place, spaces, now);
        ("home_widget", row)
    });
    insert_rows(f, rows.into_iter().chain(filtered)).await;
}

fn view_choice_row(
    tenant: Uuid,
    person: Uuid,
    now: DateTime<FixedOffset>,
) -> (&'static str, Vec<(&'static str, Value)>) {
    (
        "space_view_choice",
        vec![
            ("id", Uuid::now_v7().into()),
            ("tenant_id", tenant.into()),
            ("person_id", person.into()),
            ("account_id", Uuid::now_v7().into()),
            ("view", "live_view".into()),
            (
                "choice",
                json!({"view": "outline", "twin_order": "oldest", "zoom": "chapters"}).into(),
            ),
            ("updated_at", now.into()),
        ],
    )
}

fn connect_tool_row(
    (tenant, person): (Uuid, Uuid),
    account: Uuid,
    now: DateTime<FixedOffset>,
) -> (&'static str, Vec<(&'static str, Value)>) {
    (
        "space_connect_tool",
        vec![
            ("id", Uuid::now_v7().into()),
            ("tenant_id", tenant.into()),
            ("person_id", person.into()),
            ("account_id", account.into()),
            ("tool", "codex".into()),
            ("created_at", now.into()),
            ("updated_at", now.into()),
        ],
    )
}

// One more of each row naming the space than two purge batches take.
async fn insert_batch_overflow(f: &Fixture, (tenant, person): (Uuid, Uuid), space: Uuid) {
    let now = Utc::now().fixed_offset();
    let home = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new("home_state"))
        .and_where(Expr::col(Alias::new("person_id")).eq(person))
        .to_owned();
    let home: Uuid = f
        .database
        .query_one(&home)
        .await
        .unwrap()
        .unwrap()
        .try_get("", "id")
        .unwrap();
    let rows = (0..=8).flat_map(|at| {
        let filtered = filtered_widget((tenant, home), at, json!([space.to_string()]), now);
        let mut added = filtered_widget((tenant, home), at, json!([]), now);
        added.retain(|(column, _)| *column != "filters");
        added.push(("id", Uuid::now_v7().into()));
        added.remove(0);
        added.push(("filters", json!({}).into()));
        added.push(("from_space", space.into()));
        let object = Uuid::now_v7();
        let pin = vec![
            ("id", Uuid::now_v7().into()),
            ("tenant_id", tenant.into()),
            ("home_id", home.into()),
            ("place", at.into()),
            ("object_kind", "entry".into()),
            ("object_id", object.into()),
            ("space_id", space.into()),
            ("outer_id", object.into()),
            ("created_at", now.into()),
        ];
        [
            ("home_widget", filtered),
            ("home_widget", added),
            ("home_pin", pin),
        ]
    });
    insert_rows(f, rows).await;
}

async fn save_layout_and_card(f: &Fixture, space: &str) {
    let lead = Caller {
        channel: Some(ActorChannel::Web),
        ..f.person.clone()
    };
    let to = ("balanced", 0);
    f.state
        .run_write(async |write| change_space_template(write, &lead, ("team", space), to).await)
        .await
        .unwrap();
    insert_rows(f, card_rows(f, space).into_iter()).await;
}

fn card_rows(f: &Fixture, space: &str) -> [(&'static str, Vec<(&'static str, sea_orm::Value)>); 2] {
    let (tenant, space) = (uid(&f.person.tenant_id), uid(space));
    let person = uid(f.person.person_id());
    let now = Utc::now().fixed_offset();
    let hide = vec![
        ("id", Uuid::now_v7().into()),
        ("tenant_id", tenant.into()),
        ("space_id", space.into()),
        ("person_id", person.into()),
        ("account_id", Uuid::now_v7().into()),
        ("hidden_at", now.into()),
    ];
    let dismiss = vec![
        ("id", Uuid::now_v7().into()),
        ("tenant_id", tenant.into()),
        ("space_id", space.into()),
        ("dismissed_by", person.into()),
        ("dismissed_at", now.into()),
    ];
    [
        ("space_setup_card_hide", hide),
        ("space_setup_card_dismiss", dismiss),
    ]
}

async fn insert_rows(
    f: &Fixture,
    rows: impl Iterator<Item = (&'static str, Vec<(&'static str, sea_orm::Value)>)>,
) {
    for (table, row) in rows {
        let (columns, values): (Vec<_>, Vec<sea_orm::Value>) = row.into_iter().unzip();
        let mut insert = Query::insert();
        insert
            .into_table(Alias::new(table))
            .columns(columns.into_iter().map(Alias::new))
            .values_panic(values.into_iter().map(Expr::val));
        f.database.execute(&insert).await.unwrap();
    }
}

fn filtered_widget(
    (tenant, home): (Uuid, Uuid),
    place: i32,
    spaces: serde_json::Value,
    now: chrono::DateTime<chrono::FixedOffset>,
) -> Vec<(&'static str, sea_orm::Value)> {
    vec![
        ("id", Uuid::now_v7().into()),
        ("tenant_id", tenant.into()),
        ("home_id", home.into()),
        ("place", place.into()),
        ("kind", "feed".into()),
        ("size", "m".into()),
        ("filters", json!({ "spaces": spaces }).into()),
        ("created_at", now.into()),
    ]
}

async fn plan_blocked_child(
    f: &Fixture,
    parent: &lorebay_core::CreatedTask,
    blocker: &lorebay_core::CreatedTask,
) {
    create_entry(f, "runbooks/restore").await;
    let child = NewTask::builder()
        .title(title("Blocked at deletion"))
        .blocked_by(vec![blocker.key.clone()])
        .knowledge(vec!["runbooks/restore".to_owned()])
        .build();
    f.state
        .run_write(async |write| {
            plan_task(write, &f.agent, SPACE, parent.task_id.expose(), child).await
        })
        .await
        .unwrap();
}

async fn seed_goal_task_and_arrivals(f: &Fixture) {
    let goal_task = NewTask::builder()
        .title(title("Filed under goal"))
        .goal(Some("G-1".to_owned()))
        .build();
    let task = f
        .state
        .run_write(async |write| create_task(write, &f.agent, SPACE, goal_task).await)
        .await
        .unwrap();
    let at = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    f.state
        .run_write(async |write| pursue_goal(write, &f.agent, at).await)
        .await
        .unwrap();
    seed_round(f, at).await;
    seed_plan(f, at).await;
    seed_goal_update(f, at, &task).await;
    let verifier = f.agent_named(&f.person, "Scout").await;
    f.state
        .run_write(async |write| join_goal(write, &verifier, at).await)
        .await
        .unwrap();
    seed_goal_change(f, at).await;
    let changes = GoalChanges {
        version: 1,
        title: Some("Updated launch".into()),
        ..GoalChanges::default()
    };
    f.state
        .run_write(async |write| change_goal(write, &f.person, SPACE, "G-1", changes).await)
        .await
        .unwrap();
    let failure = NewFinding {
        verdict: Some(GoalVerdict::Fail),
        note: Some("The release is broken".into()),
        wording_version: Some(1),
        ..NewFinding::default()
    };
    f.state
        .run_write(async |write| add_finding(write, &f.person, at, "C-1", failure.clone()).await)
        .await
        .unwrap();
    let drop = GoalDrop {
        reason: "Superseded before deletion".into(),
        confirm: true,
        revision: None,
        effects: None,
    };
    f.state
        .run_write(async |write| drop_goal(write, &f.person, SPACE, "G-1", drop).await)
        .await
        .unwrap();
}

async fn seed_round(f: &Fixture, at: PursuitTarget<'_>) {
    let round = NewRound {
        spend: Some(
            lorebay_core::SpendInput::builder()
                .amount(Some(12.0))
                .unit(Some("usd".to_owned()))
                .basis(Some("metered".to_owned()))
                .as_of(Some("2026-01-01T00:00:00Z".to_owned()))
                .build(),
        ),
        headline: "Checked launch steps".into(),
        decisions: vec![DecisionInput::builder().choice("Hold launch email").build()],
        found: vec![NewRoundFound {
            words: "Staging passed smoke check".into(),
            evidence_link: None,
        }],
        findings: vec![NewRoundFinding {
            check: "C-1".into(),
            finding: NewFinding {
                verdict: Some(GoalVerdict::Pass),
                evidence: Some("https://example.com/smoke".into()),
                wording_version: Some(1),
                ..NewFinding::default()
            },
        }],
        used: Vec::new(),
        plan_read_back: None,
        read_backs: Vec::new(),
    };
    f.state
        .run_write(async |write| add_round(write, &f.agent, at, round).await)
        .await
        .unwrap();
    seed_goal_suggestions(f, at).await;
}

async fn seed_goal_suggestions(f: &Fixture, at: PursuitTarget<'_>) {
    lorebay_core::record_agent_call(&f.state, &f.agent)
        .await
        .unwrap();
    let suggestions = f.state_with(Gates {
        surfaces: vec![lorebay_core::SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    let sent = suggestions
        .run_write(async |write| {
            lorebay_core::suggest_goal(
                write,
                &f.person,
                at,
                lorebay_core::SuggestTaskInput::builder()
                    .words("Include smoke evidence")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    lorebay_core::deliver_ordinary_arrivals(&suggestions, &f.agent)
        .await
        .unwrap();
    suggestions
        .run_write(async |write| {
            lorebay_core::read_back_suggestion(
                write,
                &f.agent,
                lorebay_core::SuggestionTarget {
                    path_space: Some(SPACE),
                    suggestion_id: &sent.id,
                },
                lorebay_core::ReadBackSuggestionInput::builder()
                    .as_line("Include smoke evidence")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    suggestions
        .run_write(async |write| {
            lorebay_core::correct_suggestion(
                write,
                &f.person,
                lorebay_core::SuggestionTarget {
                    path_space: Some(SPACE),
                    suggestion_id: &sent.id,
                },
                lorebay_core::CorrectSuggestionInput::builder()
                    .words("Include final smoke evidence")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
}

async fn seed_plan(f: &Fixture, at: PursuitTarget<'_>) {
    let first = NewPlanRevision {
        base: 0,
        reason: "Initial plan before deletion".into(),
        round_cap: Some(5),
        addresses: None,
        milestones: vec![NewPlanMilestone {
            key: None,
            name: "Milestone 1".into(),
            serves: vec!["C-1".into()],
        }],
        items: vec![
            NewPlanItem {
                title: Some("First item".into()),
                brief: Some("Do first item.".into()),
                milestone: Some("#1".into()),
                serves: vec!["C-1".into()],
                ..NewPlanItem::default()
            },
            NewPlanItem {
                title: Some("Dropped item".into()),
                brief: Some("Drop in rev 2.".into()),
                ..NewPlanItem::default()
            },
        ],
    };
    let rev1 = revise(f, at, first).await;
    let second = NewPlanRevision {
        base: 1,
        reason: "Seed drop row before deletion".into(),
        round_cap: None,
        addresses: None,
        milestones: Vec::new(),
        items: vec![NewPlanItem {
            task: Some(rev1.created[0].key.clone()),
            ..NewPlanItem::default()
        }],
    };
    revise(f, at, second).await;
}

async fn revise(
    f: &Fixture,
    at: PursuitTarget<'_>,
    input: NewPlanRevision,
) -> RecordedPlanRevision {
    let (goal_id, id) = f
        .state
        .run_write(async |write| revise_plan(write, &f.agent, at, input.clone()).await)
        .await
        .unwrap();
    read_plan_revision(&f.state, &f.agent, &goal_id.to_string(), id)
        .await
        .unwrap()
}

async fn purge_space_and_tenant(
    store: &StoreFixture,
    port: Arc<StoresRecorded>,
    (live_file, live): (&lorebay_core::AgentFileStore, &str),
) {
    let f = &store.fixture;
    let tx = f.database.begin().await.unwrap();
    schedule_purge_due_now(&tx, "space").await;
    tx.commit().await.unwrap();
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let jobs = lorebay_storage::jobs(
        store.blobs.clone(),
        space_purge_registry(port, EventLog::new(Vec::new(), EventWake::default())),
        Root::new("lorebay").unwrap(),
        clock,
        (&StorageSettings::default(), DeletionLate::default()),
    );
    let runner = run_jobs(store, &f.state, jobs).await;
    wait_for_purges(f, true).await;
    assert_home_left_space(f, live).await;
    assert_display_rows_left(f, live).await;
    let content = download(store, live_file, None).await.unwrap();
    assert_eq!(bytes(content).await, b"live");
    let tx = f.database.begin().await.unwrap();
    let tenant = Scope {
        kind: ScopeKind::Tenant,
        id: uid(&f.person.tenant_id),
    };
    erase_storage_scope(&tx, tenant, &f.person.tenant_id, ErasureCause::Deletion).await;
    schedule_purge_due_now(&tx, "tenant").await;
    tx.commit().await.unwrap();
    wait_for_purges(f, false).await;
    runner.stop().await;
    let person_tables = ["space_connect_tool", "space_view_choice"];
    for table in ["home_state", "home_widget", "home_pin"]
        .into_iter()
        .chain(person_tables)
        .chain(SPACE_DISPLAY_TABLES)
    {
        assert_eq!(count_table_rows(&f.database, table).await, 0, "{table}");
    }
}

/// Only the widget filtered to the live space too is left, and the Home's revision rose.
async fn assert_home_left_space(f: &Fixture, live: &str) {
    let widgets = Query::select()
        .column(Alias::new("filters"))
        .from(Alias::new("home_widget"))
        .to_owned();
    let widgets = f.database.query_all(&widgets).await.unwrap();
    let filters: Vec<serde_json::Value> = widgets
        .iter()
        .map(|row| row.try_get("", "filters").unwrap())
        .collect();
    assert_eq!(filters, [json!({ "spaces": [live] })]);
    let revision = Query::select()
        .column(Alias::new("revision"))
        .from(Alias::new("home_state"))
        .to_owned();
    let revision = f.database.query_one(&revision).await.unwrap().unwrap();
    assert!(revision.try_get::<i64>("", "revision").unwrap() > 1);
}

async fn assert_display_rows_left(f: &Fixture, live: &str) {
    for table in SPACE_DISPLAY_TABLES {
        let rows = Query::select()
            .column(Alias::new("space_id"))
            .from(Alias::new(table))
            .to_owned();
        let rows = f.database.query_all(&rows).await.unwrap();
        let spaces: Vec<Uuid> = rows
            .iter()
            .map(|row| row.try_get("", "space_id").unwrap())
            .collect();
        assert_eq!(spaces, [uid(live)], "{table}");
    }
}

async fn schedule_purge_due_now(tx: &DatabaseTransaction, scope_kind: &str) {
    let due = DateTime::<Utc>::from(SystemTime::now() - Duration::from_secs(60)).fixed_offset();
    let update = Query::update()
        .table(Alias::new("purge_rows"))
        .value(Alias::new("due_at"), due)
        .and_where(Expr::col(Alias::new("scope_kind")).eq(scope_kind))
        .to_owned();
    assert_eq!(tx.execute(&update).await.unwrap().rows_affected(), 1);
}

async fn wait_for_purges(f: &Fixture, tenant_deferred: bool) {
    let mut pending = Query::select();
    pending
        .expr(Expr::val(1))
        .from(Alias::new("purge_rows"))
        .and_where(Expr::col(Alias::new("done_at")).is_null())
        .limit(1);
    if tenant_deferred {
        pending.and_where(Expr::col(Alias::new("scope_kind")).ne("tenant"));
    }
    let db = &f.database;
    assert!(
        eventually(WAIT, async || db
            .query_one(&pending)
            .await
            .unwrap()
            .is_none())
        .await
    );
}

const TEST_FILE_PURGE_STEP_ROWS: u32 = 2;

fn space_purge_registry(port: Arc<dyn Entitlements>, events: EventLog) -> ErasureRegistry {
    ErasureRegistry::new(
        [
            lorebay_storage::purge_functions(),
            lorebay_core::comment_purge_functions(),
            lorebay_core::pin_purge_functions(),
            lorebay_core::home_purge_functions(),
            lorebay_core::view_choice_purge_functions(),
            lorebay_core::space_layout_purge_functions(),
            lorebay_core::render_job_purge_functions(),
            file_purge_functions(port.clone(), events),
            lorebay_core::export_purge_functions(),
            lorebay_core::catch_up_purge_functions(),
            lorebay_core::record_deletion_purge_functions(port),
            lorebay_core::space_rows_purge_functions(),
            lorebay_core::tenant_purge_functions(),
        ]
        .concat(),
        [
            lorebay_core::file_location_owners(),
            lorebay_core::export_location_owners(),
        ]
        .concat(),
    )
    .and_then(|registry| {
        registry.with_personal_context(lorebay_core::personal_context_purge_function())
    })
    .unwrap()
}

async fn assert_space_purged(
    store: &StoreFixture,
    space: &Space,
    stored: Vec<(String, u64)>,
    pending: &lorebay_core::AgentFileStore,
    live: &lorebay_core::AgentFileStore,
) {
    let f = &store.fixture;
    let events = wait_for_events(&f.database, stored.len() + 1, |e| {
        e.kind == FILE_BYTES_FREED.name
    })
    .await
    .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == FILE_BYTES_FREED.name
                && e.operation == "DeleteSpaceRows"
                && e.refs.space_id == Some(uid(&space.id)))
            .count(),
        stored.len()
    );
    let receipts = storage_receipts(&f.database).await;
    assert_eq!(receipts.len(), stored.len() + 2);
    let agent = f.agent.agent_id().unwrap();
    for (id, bytes) in stored {
        let expected = json!({"origin": "DeleteSpaceRows", "effect": {
            "id": id, "bytes": bytes, "person_id": f.person.person_id(), "agent_id": agent,
        }});
        assert!(receipts.contains(&expected), "{expected}");
    }
    assert!(receipts.contains(
        &json!({"origin": "DeleteSpaceRows", "effect": {"store_id": pending.id, "size": null}})
    ));
    assert!(
        receipts.contains(&json!({"origin": "DeleteTenantRows", "effect": {
            "id": live.id, "bytes": 4, "person_id": f.person.person_id(), "agent_id": agent,
        }}))
    );
    assert_retained_short_link(f, space).await;
    assert_plan_tables_purged(f, uid(&f.person.tenant_id)).await;
}

async fn assert_plan_tables_purged(f: &Fixture, tenant_id: Uuid) {
    for table in [
        "space_goal_plan",
        "space_goal_plan_milestone",
        "space_goal_plan_milestone_check",
        "space_goal_plan_item",
        "space_goal_plan_item_check",
        "space_goal_plan_drop",
    ] {
        let query = Query::select()
            .expr(Expr::val(1))
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new("tenant_id")).eq(tenant_id))
            .to_owned();
        assert!(
            f.database.query_one(&query).await.unwrap().is_none(),
            "{table}"
        );
    }
}

async fn assert_retained_short_link(f: &Fixture, space: &Space) {
    let address = space.short_link.as_deref().unwrap();
    let token = address.rsplit('/').next().unwrap();
    let link = read_space_link(&f.state, &f.person, token).await;
    missing(link.unwrap_err());
    let space_id = uid(&space.id);
    let tenant_id = uid(&f.person.tenant_id);
    for (table, column, value, present) in [
        ("space", "id", Expr::val(space_id), false),
        ("space_task", "space_id", Expr::val(space_id), false),
        ("space_search_name", "space_id", Expr::val(space_id), false),
        ("space_goal", "space_id", Expr::val(space_id), false),
        ("space_goal_pursuit", "space_id", Expr::val(space_id), false),
        ("space_goal_round", "tenant_id", Expr::val(tenant_id), false),
        (
            "space_goal_round_decision",
            "tenant_id",
            Expr::val(tenant_id),
            false,
        ),
        (
            "space_goal_round_found",
            "tenant_id",
            Expr::val(tenant_id),
            false,
        ),
        (
            "space_goal_verifier",
            "space_id",
            Expr::val(space_id),
            false,
        ),
        (
            "space_goal_finding",
            "tenant_id",
            Expr::val(tenant_id),
            false,
        ),
        ("agent_arrival", "space_id", Expr::val(space_id), false),
        ("short_link", "token", Expr::val(token), true),
    ] {
        let query = Query::select()
            .expr(Expr::val(1))
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new(column)).eq(value))
            .to_owned();
        assert_eq!(
            f.database.query_one(&query).await.unwrap().is_some(),
            present,
            "{table}"
        );
    }
}

async fn drain_space_consumers(store: &StoreFixture, consumers: &[Arc<dyn ChangeConsumer>]) {
    let db = store.runtime.connection();
    let through = lorebay_core::head_position(db).await.unwrap();
    let jobs = log_jobs(consumers, &EventWake::default()).unwrap();
    let runner = run_jobs(store, &store.fixture.state, jobs).await;
    for consumer in consumers {
        assert!(
            eventually(WAIT, async || {
                applied_position(db, consumer.name())
                    .await
                    .unwrap()
                    .is_some_and(|position| position >= through)
            })
            .await
        );
        assert!(parked_events(db, consumer.name()).await.unwrap().is_empty());
    }
    runner.stop().await;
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
    helpers::archive_space_confirmed(&f.state, &f.person, SPACE)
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
    // Seed the goal-bound row too: this fixture runs with Achievement requests released.
    let now = Utc::now().fixed_offset();
    let row = vec![
        ("id", Uuid::now_v7().into()),
        ("tenant_id", uid(&f.person.tenant_id).into()),
        ("goal_id", goal.id.into()),
        ("session_id", Uuid::now_v7().into()),
        ("decision", "confirm".into()),
        ("expires_at", now.into()),
        ("created_at", now.into()),
    ];
    insert_rows(f, once(("space_step_up", row))).await;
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
    let created = f
        .state
        .run_write(async |write| create_knowledge_entry(write, &f.person, SPACE, entry).await)
        .await
        .unwrap();
    if let KnowledgeWriteOutcome::Direct(written) = created {
        f.state
            .run_write(async |write| {
                mark_knowledge_up_to_date(
                    write,
                    &f.person,
                    SPACE,
                    vec![KnowledgeMarkTarget::new(
                        KnowledgeTarget::new(None, Some(written.entry.id)).unwrap(),
                        1,
                    )],
                    None,
                )
                .await
            })
            .await
            .unwrap();
    }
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

async fn seed_goal_update(f: &Fixture, goal: PursuitTarget<'_>, task: &CreatedTask) {
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Launch preparation delivered".to_owned()))
            .build(),
    )
    .unwrap();
    f.state
        .run_write(async |w| {
            finish_task(
                w,
                &f.agent,
                target(task),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Done)
                    .result(Some(result))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let input = NewGoalUpdate {
        headline: Some("Launch preparation ready".into()),
        health: Some(GoalHealthValue::OnTrack),
        results: vec![NewRoundUsed {
            task: task.task_id.expose().to_owned(),
            version: 1,
        }],
        ..NewGoalUpdate::default()
    };
    f.state
        .run_write(async |w| add_goal_update(w, &f.agent, goal, input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn delete_space_requires_confirmation_and_exact_name() {
    databases(async |f| {
        f.space().await;
        let space = archive(f).await;

        assert!(matches!(
            delete_space(&f.state, &f.person, &space.id, false, None).await,
            Err(SpaceError::DeleteConfirm(_))
        ));
        let wrong_name = format!("{} ", space.name);
        assert!(matches!(
            delete_space(&f.state, &f.person, &space.id, true, Some(&wrong_name)).await,
            Err(SpaceError::Input(SpaceInputError::NameMismatch))
        ));

        let remaining = read_space(&f.state, &f.person, &space.id).await.unwrap();
        assert_eq!(remaining.id, space.id);
    })
    .await;
}

#[tokio::test]
async fn delete_space_passes_storage_attribution_to_in_write_consumer() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Store evidence").await;
        let file = start(store, &f.state, &task, 4).await.unwrap();
        put(store, &task, &file, 0, b"data".to_vec()).await.unwrap();
        report(store, &f.state, &task, &file, 4).await.unwrap();
        archive(f).await;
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
                    held_bytes: 4,
                }],
            }]
        );
    })
    .await;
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
        _tx: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            for event in events
                .iter()
                .filter(|event| event.kind == SPACE_DELETED.name)
            {
                self.totals
                    .lock()
                    .unwrap()
                    .push(event.deleted_space.clone().unwrap());
            }
            Ok(())
        })
    }
}

async fn seed_goal_change(f: &Fixture, at: PursuitTarget<'_>) {
    let proposal = serde_json::from_value(
        json!({"version":1,"title":"Proposed launch","rationale":"Clarify the scope"}),
    )
    .unwrap();
    f.state
        .run_write(async |write| {
            lorebay_core::propose_goal_change(write, &f.agent, at, proposal).await
        })
        .await
        .unwrap();
}

async fn submit_task_proposal(fixture: &Fixture, task: &CreatedTask, path: &str) -> Uuid {
    let entry =
        NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Content".into()).unwrap();
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(task)),
                PersonRequestContent::Create {
                    entry,
                    rationale: Some("From task".into()),
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request
        .details
        .id
        .parse()
        .unwrap()
}

async fn seed_beaten_hold(fixture: &Fixture) -> Uuid {
    let payload = json!({
        "to": fixture.person.person_id,
        "question": "Hold?",
        "options": [{"label": "A", "recommended": true}],
        "wait": false
    });
    let opened = fixture
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                serde_json::from_value(payload).map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await
        .unwrap();
    let req_id = opened.request.details.id;
    let words = serde_json::to_value(opened.request.details.words.unwrap()).unwrap();
    let option = words["options"][0]["id"].as_str().unwrap().to_owned();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let held = answer_hold(
        fixture,
        &web,
        &req_id,
        RequestAnswer {
            option: Some(option),
            hold: Some(true),
            ..RequestAnswer::default()
        },
    )
    .await;
    let hold_id = held.request.details.hold.unwrap().id;
    answer_hold(
        fixture,
        &fixture.person,
        &req_id,
        RequestAnswer {
            text: Some("Beat".into()),
            held: Some(hold_id),
            ..RequestAnswer::default()
        },
    )
    .await;
    req_id.parse().unwrap()
}

async fn answer_hold(
    fixture: &Fixture,
    caller: &Caller,
    req_id: &str,
    answer: RequestAnswer,
) -> lorebay_core::DecidedRequest {
    fixture
        .state
        .run_write(async |write| answer_request(write, caller, SPACE, req_id, answer).await)
        .await
        .unwrap()
}

async fn seed_handoff_assignment(fixture: &Fixture) -> Uuid {
    let carol = seed_tenant_person(fixture, "carol").await;
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "carol",
        SpaceRole::Admin,
    )
    .await
    .unwrap();
    let mut found = None;
    for idx in 0..3 {
        let entry = NewKnowledgeEntry::new(
            format!("Handoff {idx}"),
            None,
            "Summary".into(),
            "Content".into(),
        )
        .unwrap();
        let req = fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &fixture.agent,
                    PersonRequestSource::Space(SPACE),
                    PersonRequestContent::Create {
                        entry,
                        rationale: Some("Rotate".into()),
                    },
                )
                .await
            })
            .await
            .unwrap()
            .person_request;
        if req.details.waits_on.as_ref().map(|p| p.id.as_str()) == Some(carol.person_id.as_str()) {
            change_space_member_role(
                &fixture.state,
                &fixture.person,
                SPACE,
                "carol",
                SpaceRole::Viewer,
            )
            .await
            .unwrap();
            found = Some(req.details.id.parse().unwrap());
            break;
        }
    }
    found.unwrap()
}

async fn seed_tenant_person(fixture: &Fixture, name: &str) -> Caller {
    let id = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new(name.into(), name.into())?,
            )
            .await
        })
        .await
        .unwrap();
    Caller {
        person_id: id,
        ..fixture.person.clone()
    }
}
