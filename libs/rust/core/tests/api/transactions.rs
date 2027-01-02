use crate::helpers::preview_delete;
use lorebay_core::{
    AgentFileError, AgentMembershipEffect, CallTarget, CallerError, CreatedTask, FileAt,
    FileVersionDeletion, LibraryState, NewCheckpoint, RecordRef, Refs, RemovalConfirmation,
    SpaceMemberFilters, TaskGroupQuery, TaskState, WriteOperation, WriteOutcome, WriteScope,
    add_checkpoint, claim_task, create_task, delete_task, end_sponsored_agent_work,
    list_space_members, list_task_groups, plan_task, read_space, start_agent_file_store,
};
use std::slice::from_ref;

use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, Order, TransactionTrait};
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Pause, Records, SPACE, agent_file_store_input, complete, filters, new_space,
    page, put, register, target, title, with_postgres, with_sqlite,
};

#[tokio::test]
async fn failed_departure_commit_preserves_agent_membership() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Rollback departure").await;
        let space = read_space(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap()
            .id
            .parse()
            .unwrap();
        let roster = || async {
            let members = list_space_members(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                SpaceMemberFilters::default(),
            )
            .await
            .unwrap()
            .items;
            serde_json::to_value(members).unwrap()
        };
        let before = roster().await;
        let state = fixture.state_with(Gates {
            commit_error: Some("commit refused"),
            ..Gates::default()
        });
        let error = state
            .run_write(async |write| {
                write
                    .begin_operation(
                        &fixture.person,
                        WriteOperation::RemoveAgent,
                        CallTarget::Space(SPACE),
                    )
                    .await??;
                let effects = end_sponsored_agent_work(
                    write,
                    &fixture.person.tenant_id,
                    fixture.person.person_id(),
                    (space, AgentMembershipEffect::Remove),
                    "sponsor_removed",
                )
                .await?;
                assert_eq!((effects.spaces, effects.working_tasks), (1, 1));
                write.record(
                    WriteOperation::RemoveAgent,
                    &fixture.person.tenant_id,
                    Vec::new(),
                );
                write.record_departure(&effects)?;
                Ok::<_, anyhow::Error>(())
            })
            .await
            .unwrap_err();
        assert_eq!(error.root_cause().to_string(), "commit refused");
        assert_eq!(roster().await, before);
        assert_eq!(fixture.read(&task).await.task.state, TaskState::Working);
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_leaves_no_writes_when_second_operation_fails() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                create_task(write, &fixture.agent, SPACE, title("First")).await?;
                create_task(write, &fixture.agent, "second-team", title("Missing space")).await
            })
            .await;
        assert_eq!(outcome.unwrap_err().code(), "space.not_found");
        transaction.rollback().await.unwrap();
        let tasks = list_task_groups(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            TaskGroupQuery {
                filters: filters(None),
                group: None,
                without_prompt: false,
            },
        )
        .await
        .unwrap();
        assert!(tasks.items.is_empty());
        assert_eq!(fixture.task("After failure").await.key, "T-1");
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_rejects_caught_registration_error() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let streams = fixture.streams.clone();
        let task = fixture.task("Existing task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person, "second-team").await?;
                let error = start_agent_file_store(
                    write,
                    &streams,
                    &fixture.person,
                    target(&task),
                    agent_file_store_input(),
                )
                .await
                .unwrap_err();
                assert!(
                    matches!(error, AgentFileError::Caller(CallerError::InvalidSession)),
                    "{error:?}"
                );
                Ok::<_, anyhow::Error>(())
            })
            .await;
        assert!(
            outcome
                .unwrap_err()
                .to_string()
                .contains("complete every library operation")
        );
        transaction.rollback().await.unwrap();
        assert_eq!(
            read_space(&fixture.state, &fixture.person, "second-team")
                .await
                .unwrap_err()
                .code(),
            "space.not_found"
        );
        assert!(fixture.read(&task).await.files.is_empty());
        assert_eq!(fixture.task("After refusal").await.key, "T-2");
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions verify the adapter commit payload"
)]
async fn ordered_records(fixture: &Fixture) {
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let transaction = fixture.database.begin().await.unwrap();
    let outcome = state
        .run_write_in_transaction(&transaction, async |write| {
            let (_, space) = new_space(write, &fixture.person, SPACE).await?;
            super::helpers::admit_agent(write, &fixture.agent, SPACE).await?;
            let started = create_task(write, &fixture.agent, SPACE, title("Started")).await?;
            let planned = plan_task(
                write,
                &fixture.agent,
                SPACE,
                started.task_id.expose(),
                title("Planned"),
            )
            .await?;
            Ok::<_, anyhow::Error>((space, planned, started))
        })
        .await
        .unwrap();
    let (space, planned, started) = &outcome.value;
    assert_eq!(planned.key, "T-2");
    assert_eq!(started.key, "T-1");
    assert_eq!(outcome.records.len(), 4);
    assert!(records.lock().unwrap().is_empty());
    state
        .finish_write(
            transaction,
            &outcome.records,
            outcome.rate_limit_reservation,
        )
        .await
        .unwrap();
    assert_ordered_records(fixture, &records, &space.id).await;
    assert_committed_tasks(fixture, planned, started).await;
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(started)).await)
        .await
        .unwrap();
    let detached = fixture.read(planned).await.task;
    assert!(detached.parent.is_none());
    fixture
        .state
        .run_write(async |write| claim_task(write, &fixture.agent, target(planned)).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn run_write_in_transaction_preserves_files_until_product_commits() {
    with_postgres(async |fixture| handed_files(fixture, fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions require complete committed references"
)]
async fn assert_ordered_records(fixture: &Fixture, records: &Records, space: &str) {
    let (space_id, tasks) = persisted_ids(fixture).await;
    assert_eq!(tasks.len(), 2);
    assert_eq!(space_id.to_string(), space);
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0].len(), 4);
    for ((record, (kind, id, operation)), caller) in committed[0]
        .iter()
        .zip([
            ("space", space_id, WriteOperation::CreateSpace),
            (
                "agent",
                fixture.agent.agent_id().unwrap(),
                WriteOperation::JoinSpace,
            ),
            ("task", tasks[0], WriteOperation::StartTask),
            ("task", tasks[1], WriteOperation::CreateTask),
        ])
        .zip([
            &fixture.person,
            &fixture.agent,
            &fixture.agent,
            &fixture.agent,
        ])
    {
        assert_eq!(record.operation, operation);
        let actual = record.caller.as_ref().unwrap();
        assert_eq!(actual.person_id, caller.person_id);
        assert_eq!(actual.agent, caller.agent);
        assert_eq!(actual.tenant_id, caller.tenant_id);
        assert_eq!(record.scope, WriteScope::Tenant(caller.tenant_id.clone()));
        assert_eq!(record.space_id.as_deref(), Some(space));
        assert_eq!(record.refs, [expected_ref(kind, id, space_id)]);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads the committed space and both tasks"
)]
async fn assert_committed_tasks(fixture: &Fixture, planned: &CreatedTask, started: &CreatedTask) {
    assert_eq!(
        list_task_groups(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            TaskGroupQuery {
                filters: filters(None),
                group: None,
                without_prompt: false
            },
        )
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|task| task.key)
        .collect::<Vec<_>>(),
        [started.key.clone(), planned.key.clone()]
    );
}

#[tokio::test]
async fn run_write_in_transaction_returns_records_for_each_operation_sqlite() {
    with_sqlite(async |fixture, _| ordered_records(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads actual committed object identities"
)]
async fn persisted_ids(fixture: &Fixture) -> (Uuid, Vec<Uuid>) {
    let space = fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("space"))
                .and_where(
                    Expr::col(Alias::new("tenant_id"))
                        .eq(Uuid::parse_str(&fixture.person.tenant_id).unwrap()),
                ),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index::<Uuid>(0)
        .unwrap();
    let tasks = fixture
        .database
        .query_all(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("space_task"))
                .and_where(Expr::col(Alias::new("space_id")).eq(space))
                .order_by(Alias::new("number"), Order::Asc),
        )
        .await
        .unwrap()
        .iter()
        .map(|row| row.try_get_by_index(0).unwrap())
        .collect();
    (space, tasks)
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario prepares a handed file deletion without committing"
)]
async fn pending_delete(
    fixture: &Fixture,
    state: &LibraryState,
    _task: &CreatedTask,
    key: &str,
) -> (DatabaseTransaction, WriteOutcome<()>) {
    let preview = preview_delete(state, &fixture.person, key, 1).await;
    let transaction = fixture.database.begin().await.unwrap();
    let outcome = state
        .run_write_in_transaction(&transaction, async |write| {
            lorebay_core::delete_file_version(
                write,
                &fixture.person,
                FileAt {
                    space: SPACE,
                    file: key,
                },
                FileVersionDeletion {
                    version: 1,
                    reason: "No longer needed".into(),
                    confirm: RemovalConfirmation::Confirmed(preview.confirmation),
                },
            )
            .await
        })
        .await
        .unwrap();
    (transaction, outcome)
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies rollback and finalizer boundaries on one task"
)]
async fn handed_files(fixture: &Fixture, observer: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Deferred deletion").await;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    checkpoint_records(fixture, &state, &task, &records).await;
    records.lock().unwrap().clear();
    let file = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
    put(fixture, &file, b"result").await;
    complete(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(&task),
        &file.id,
    )
    .await
    .unwrap();
    let (transaction, outcome) = pending_delete(fixture, &state, &task, &file.key).await;
    assert_eq!(observer.read(&task).await.files.len(), 1);
    transaction.rollback().await.unwrap();
    drop(outcome);
    assert!(records.lock().unwrap().is_empty());
    assert_eq!(fixture.read(&task).await.files.len(), 1);
    reject_handed_file(fixture, &task, &file.key, &records).await;
    finish_handed_file(fixture, observer, &task, &file.key, &records).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies real checkpoint identity before file deletion"
)]
async fn checkpoint_records(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    records: &Records,
) {
    let added = state
        .run_write(async |write| {
            add_checkpoint(
                write,
                &fixture.agent,
                target(task),
                NewCheckpoint {
                    used: Vec::new(),
                    spend: None,
                    headline: "Checkpoint".to_owned().try_into().unwrap(),
                    body: None,
                    steps: None,
                    result: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let (space, tasks) = persisted_ids(fixture).await;
    let mut expected = expected_ref(
        "checkpoint",
        Uuid::parse_str(&added.checkpoint.id).unwrap(),
        space,
    );
    expected.outermost = Some(RecordRef::builder().kind("task").id(tasks[0]).build());
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), 1);
    assert_eq!(committed[0][0].operation, WriteOperation::AddCheckpoint);
    assert_eq!(committed[0][0].refs.as_slice(), from_ref(&expected));
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario refuses the adapter commit while deletion bytes are pending"
)]
async fn reject_handed_file(fixture: &Fixture, task: &CreatedTask, key: &str, records: &Records) {
    let state = fixture.state_with(Gates {
        commit_error: Some("commit refused"),
        records: Some(records.clone()),
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    let (transaction, outcome) = pending_delete(fixture, &state, task, key).await;
    let error = state
        .finish_write(
            transaction,
            &outcome.records,
            outcome.rate_limit_reservation,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("commit refused"));
    assert_eq!(fixture.read(task).await.files.len(), 1);
    assert!(records.lock().unwrap().is_empty());
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario observes pending bytes before and after the real adapter commit"
)]
async fn finish_handed_file(
    fixture: &Fixture,
    observer: &Fixture,
    task: &CreatedTask,
    key: &str,
    records: &Records,
) {
    let gate = Pause::default();
    let state = fixture.state_with(Gates {
        before_commit: Some(gate.gate()),
        records: Some(records.clone()),
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    let (transaction, outcome) = pending_delete(fixture, &state, task, key).await;
    let finish = tokio::spawn(async move {
        state
            .finish_write(
                transaction,
                &outcome.records,
                outcome.rate_limit_reservation,
            )
            .await
    });
    gate.reached().await;
    assert_eq!(observer.read(task).await.files.len(), 1);
    gate.release();
    finish.await.unwrap().unwrap();
    assert!(fixture.read(task).await.files.is_empty());
    assert_eq!(records.lock().unwrap().len(), 1);
}

fn expected_ref(kind: &str, id: Uuid, space: Uuid) -> Refs {
    Refs::builder()
        .space_id(Some(space))
        .record(Some(RecordRef::builder().kind(kind).id(id).build()))
        .build()
}
