use crate::space_hold::review_hold;
use anyhow::Context;
use lorebay_core::{
    CreatedTask, LibraryState, NewCheckpoint, RecordRef, Refs, TaskEnding, TaskFinishInput,
    TaskGroupQuery, TaskResultDraft, TaskResultInput, WriteOperation, WriteOutcome, WriteScope,
    add_checkpoint, claim_task, create_task, delete_agent_file, delete_task, finish_task,
    list_task_groups, plan_task, read_space, start_agent_file_store,
};
use std::slice::from_ref;
use std::{sync::Arc, time::Duration};

use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{
    ConnectionTrait, DatabaseTransaction, Order, SqliteTransactionMode, TransactionOptions,
    TransactionTrait,
};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Pause, Records, SPACE, TIMEOUT, admit_agent, agent_file_store_input,
    backend_pid, complete, filters, finish_registration, new_space, page, put, register, target,
    title, with_postgres, with_sqlite,
};

const BEGIN_BLOCKED: Duration = Duration::from_millis(200);

#[tokio::test]
async fn run_write_in_transaction_leaves_no_writes_when_product_rolls_back() {
    with_postgres(async |fixture| {
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person, SPACE).await.unwrap();
                admit_agent(write, &fixture.agent, SPACE).await.unwrap();
                create_task(write, &fixture.agent, SPACE, title("New space work")).await
            })
            .await
            .unwrap();
        assert_eq!(outcome.records.len(), 3);
        transaction.rollback().await.unwrap();
        assert_eq!(
            read_space(&fixture.state, &fixture.person, SPACE)
                .await
                .unwrap_err()
                .code(),
            "space.not_found"
        );
        fixture.space().await;
        assert!(
            list_task_groups(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                TaskGroupQuery {
                    filters: filters(None),
                    group: None,
                },
            )
            .await
            .unwrap()
            .items
            .is_empty()
        );
        check_rolled_back_counter(fixture).await.unwrap();
        departure_rollback(fixture).await;
    })
    .await;
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        departure_rollback(fixture).await;
    })
    .await;
}

async fn check_rolled_back_counter(fixture: &Fixture) -> anyhow::Result<()> {
    let counter_check = fixture.task("After rollback").await;
    assert_eq!(counter_check.key, "T-1");
    fixture
        .state
        .run_write(async |write| {
            finish_task(
                write,
                &fixture.agent,
                target(&counter_check),
                TaskFinishInput {
                    title: None,
                    result: Some(TaskResultInput::try_new(
                        TaskResultDraft::builder()
                            .headline(Some("Done".to_owned()))
                            .build(),
                    )?),
                    review: None,
                    reviewer: None,
                    ending: TaskEnding::Done,
                },
            )
            .await
        })
        .await?;
    Ok(())
}

#[expect(
    clippy::unwrap_used,
    clippy::too_many_lines,
    reason = "one Host rollback checks selected work, membership and events after append"
)]
async fn departure_rollback(fixture: &Fixture) {
    use lorebay_core::{
        AgentMembershipEffect, AskQuestion, CallTarget, NewKnowledgeEntry, PersonRequestContent,
        PersonRequestSource, ask_question, end_sponsored_agent_work,
        preview_sponsored_agent_departure, submit_person_request,
    };
    let task = fixture.task("Rollback departure").await;
    let request = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(&task)),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "rollback-guide".into(),
                        None,
                        "Review".into(),
                        "Body".into(),
                    )?,
                    rationale: Some("Publish the guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                AskQuestion::builder()
                    .to(fixture.person.person_id.clone())
                    .question("Continue rollback work?")
                    .task_id(Some(task.task_id.clone()))
                    .wait(true)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let id = &request.person_request.details.id;
    let before = departure_snapshot(fixture, &task, id).await;
    let state = fixture.state_with(Gates {
        commit_error: Some("commit refused"),
        ..Gates::default()
    });
    let transaction = fixture.database.begin().await.unwrap();
    let space = Uuid::parse_str(
        &read_space(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap()
            .id,
    )
    .unwrap();
    let preview = preview_sponsored_agent_departure(
        &transaction,
        &fixture.person.tenant_id,
        fixture.person.person_id(),
        (Some(space), AgentMembershipEffect::Remove),
    )
    .await
    .unwrap();
    let outcome = state
        .run_write_in_transaction(&transaction, async |write| {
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
            write.record(
                WriteOperation::RemoveAgent,
                &fixture.person.tenant_id,
                Vec::new(),
            );
            write.record_departure(&effects)?;
            Ok::<_, anyhow::Error>(effects)
        })
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&outcome.value).unwrap(),
        serde_json::to_value(preview).unwrap()
    );
    assert_eq!(outcome.records.len(), 2);
    let exit = &outcome.records[0];
    assert_eq!(exit.event_kind, Some(lorebay_core::AGENT_REMOVED));
    assert_eq!(
        exit.refs[0].record.as_ref().unwrap().id.to_string(),
        fixture.agent.agent().unwrap()
    );
    assert_eq!(outcome.records[1].work_transitions.len(), 3);
    assert_eq!(
        (outcome.value.working_tasks, outcome.value.requests),
        (1, 2)
    );
    assert_eq!(
        Some(outcome.value.withdrawn_request_keys[0].key.as_str()),
        request.person_request.details.key.as_deref()
    );
    let error = state
        .finish_write(
            transaction,
            &outcome.records,
            outcome.rate_limit_reservation,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("commit refused"));
    assert_eq!(departure_snapshot(fixture, &task, id).await, before);
}

#[expect(
    clippy::unwrap_used,
    reason = "snapshot the observable work and event prefix around a refused commit"
)]
async fn departure_snapshot(
    fixture: &Fixture,
    task: &CreatedTask,
    request: &str,
) -> serde_json::Value {
    use lorebay_core::{list_space_members, read_person_request_by_id};
    let members = list_space_members(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        lorebay_core::SpaceMemberFilters::default(),
    )
    .await
    .unwrap();
    let roster = members.items;
    serde_json::json!({
        "task": fixture.read(task).await.task,
        "request": read_person_request_by_id(&fixture.state, &fixture.person, request).await.unwrap(),
        "members": roster,
        "events": super::helpers::wait_for_events(&fixture.database, 1, |event| {
            event.operation == "AskQuestion"
        }).await.unwrap(),
    })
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
                assert_eq!(error.code(), "task.agent_only");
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

#[tokio::test]
async fn run_write_in_transaction_finishes_when_handed_transactions_overlap() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let streams = fixture.streams.clone();
        let first_task = fixture.task("First task").await;
        let second_task = fixture.task("Second task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let first = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                start_agent_file_store(
                    write,
                    &streams,
                    &fixture.agent,
                    target(&first_task),
                    agent_file_store_input(),
                )
                .await
            })
            .await
            .unwrap();
        let state = fixture.state.clone();
        let database = fixture.database.clone();
        let agent = fixture.agent.clone();
        let existing = second_task.clone();
        let (report, mut pids) = mpsc::unbounded_channel();
        let second = tokio::spawn(async move {
            let transaction = database.begin().await.unwrap();
            report.send(backend_pid(&transaction).await).unwrap();
            let outcome = state
                .run_write_in_transaction(&transaction, async |write| {
                    start_agent_file_store(
                        write,
                        &streams,
                        &agent,
                        target(&existing),
                        agent_file_store_input(),
                    )
                    .await
                })
                .await
                .unwrap();
            transaction.commit().await.unwrap();
            outcome
        });
        fixture
            .wait_for_lock(super::helpers::next_pid(&mut pids).await)
            .await;
        transaction.commit().await.unwrap();
        let second = timeout(TIMEOUT, second).await.unwrap().unwrap();
        assert_eq!(first.records.len(), 1);
        assert_eq!(second.records.len(), 1);
        let first = finish_registration(fixture, &first_task, first.value).await;
        let second = finish_registration(fixture, &second_task, second.value).await;
        assert_eq!(first.key, "F-1");
        assert_eq!(second.key, "F-2");
        assert_eq!(fixture.read(&first_task).await.files[0].key, first.key);
        assert_eq!(fixture.read(&second_task).await.files[0].key, second.key);
    })
    .await;
}

#[tokio::test]
async fn run_write_finishes_when_handed_transaction_refuses_existing_task() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let streams = fixture.streams.clone();
        let task = fixture.task("Shared task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let (report_pid, mut pids) = mpsc::unbounded_channel();
        let state = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let agent = fixture.agent.clone();
        let existing = task.clone();
        let (start, started) = oneshot::channel();
        let registration = tokio::spawn(async move {
            started.await.unwrap();
            state
                .run_write(async |write| {
                    start_agent_file_store(
                        write,
                        &streams,
                        &agent,
                        target(&existing),
                        agent_file_store_input(),
                    )
                    .await
                })
                .await
                .unwrap()
        });
        let result = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                create_task(write, &fixture.agent, SPACE, title("Counter lock")).await?;
                start.send(()).unwrap();
                fixture
                    .wait_for_lock(super::helpers::next_pid(&mut pids).await)
                    .await;
                let content = NewCheckpoint {
                    headline: "Refused before task lock".to_owned().try_into().unwrap(),
                    body: None,
                    steps: None,
                };
                add_checkpoint(write, &fixture.agent, target(&task), content).await
            });
        let error = timeout(TIMEOUT, result).await.unwrap().unwrap_err();
        assert_eq!(error.code(), "server.internal");
        assert!(
            error
                .to_string()
                .contains("space created by this transaction")
        );
        transaction.rollback().await.unwrap();
        let file = timeout(TIMEOUT, registration).await.unwrap().unwrap();
        assert_eq!(file.key, "F-1");
        assert!(fixture.read(&task).await.outline.unwrap().items.is_empty());
        assert_eq!(fixture.task("Counter restored").await.key, "T-2");
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_refuses_existing_space_after_create() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let transaction = fixture.database.begin().await.unwrap();
        let result = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person, "second-team")
                    .await
                    .unwrap();
                create_task(write, &fixture.agent, SPACE, title("Existing space")).await
            })
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.code(), "server.internal");
        assert!(
            error
                .to_string()
                .contains("space created by this transaction")
        );
        transaction.rollback().await.unwrap();
        assert_eq!(
            read_space(&fixture.state, &fixture.person, "second-team")
                .await
                .unwrap_err()
                .code(),
            "space.not_found"
        );
        assert!(
            list_task_groups(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                TaskGroupQuery {
                    filters: filters(None),
                    group: None,
                },
            )
            .await
            .unwrap()
            .items
            .is_empty()
        );
        assert_eq!(fixture.task("After refusal").await.key, "T-1");
    })
    .await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one ordered SQLite writer and explicit membership scenario"
)]
async fn run_write_in_transaction_commits_new_space_when_sqlite_writer_waits() {
    with_sqlite(async |fixture, other| {
        fixture.space().await;
        let transaction = fixture
            .database
            .begin_with_options(TransactionOptions {
                sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                ..Default::default()
            })
            .await
            .unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person, "second-team").await?;
                super::helpers::admit_agent(write, &fixture.agent, "second-team").await?;
                let task =
                    create_task(write, &fixture.agent, "second-team", title("New work")).await?;
                Ok::<_, anyhow::Error>(task)
            })
            .await
            .unwrap();
        assert_eq!(
            outcome
                .records
                .iter()
                .map(|record| record.operation)
                .collect::<Vec<_>>(),
            [
                WriteOperation::CreateSpace,
                WriteOperation::JoinSpace,
                WriteOperation::StartTask
            ]
        );
        let begin_started = Arc::new(Notify::new());
        let state = other.state_with(Gates {
            begin_started: Some(begin_started.clone()),
            ..Gates::default()
        });
        let agent = other.agent.clone();
        let (begun, mut begin_finished) = oneshot::channel();
        let concurrent = tokio::spawn(async move {
            state
                .run_write(async |write| {
                    begun.send(()).unwrap();
                    create_task(write, &agent, SPACE, title("Existing space work")).await
                })
                .await
                .unwrap()
        });
        timeout(TIMEOUT, begin_started.notified()).await.unwrap();
        assert!(timeout(BEGIN_BLOCKED, &mut begin_finished).await.is_err());
        transaction.commit().await.unwrap();
        timeout(TIMEOUT, begin_finished).await.unwrap().unwrap();
        let concurrent = timeout(TIMEOUT, concurrent).await.unwrap().unwrap();
        let created = fixture.read_in_space("second-team", &outcome.value).await;
        assert_eq!(created.task.title, "New work");
        assert_eq!(
            fixture.read(&concurrent).await.task.title,
            "Existing space work"
        );
    })
    .await;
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
    task: &CreatedTask,
    key: &str,
) -> (DatabaseTransaction, WriteOutcome<()>) {
    let transaction = fixture.database.begin().await.unwrap();
    let outcome = state
        .run_write_in_transaction(&transaction, async |write| {
            delete_agent_file(write, &fixture.person, target(task), key).await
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
                    headline: "Checkpoint".to_owned().try_into().unwrap(),
                    body: None,
                    steps: None,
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

#[tokio::test]
async fn space_state_changes_serialize_with_writes() {
    with_postgres(async |fixture| check_space_state_serialization(fixture).await.unwrap()).await;
}

async fn check_space_state_serialization(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{archive_space_in, restore_space_in};

    fixture.space().await;
    let (state, person) = (&fixture.state, &fixture.person);
    let writer = fixture.database.begin().await?;
    state
        .run_write_in_transaction(&writer, async |write| {
            create_task(write, &fixture.agent, SPACE, title("Before archive")).await
        })
        .await?;
    let timed = short_lock_transaction(fixture).await?;
    let error = state
        .run_write_in_transaction(&timed, async |write| {
            archive_space_in(write, person, SPACE, true).await
        })
        .await
        .err()
        .context("archive must wait for an earlier write")?;
    assert!(error.to_string().contains("lock timeout"), "{error}");
    timed.rollback().await?;
    writer.commit().await?;

    verify_hold_commit_gate(fixture).await?;
    let archiver = fixture.database.begin().await?;
    state
        .run_write_in_transaction(&archiver, async |write| {
            archive_space_in(write, person, SPACE, true).await
        })
        .await?;
    let timed = short_lock_transaction(fixture).await?;
    let error = state
        .run_write_in_transaction(&timed, async |write| {
            create_task(write, &fixture.agent, SPACE, title("After archive")).await
        })
        .await
        .err()
        .context("write must wait for the archive")?;
    assert!(error.to_string().contains("lock timeout"), "{error}");
    timed.rollback().await?;
    let timed = short_lock_transaction(fixture).await?;
    let error = state
        .run_write_in_transaction(&timed, async |write| {
            restore_space_in(write, person, SPACE).await
        })
        .await
        .err()
        .context("restore must wait for the archive")?;
    assert!(error.to_string().contains("lock timeout"), "{error}");
    timed.rollback().await?;
    archiver.commit().await?;

    let result = state
        .run_write(async |write| {
            create_task(write, &fixture.agent, SPACE, title("After archive")).await
        })
        .await;
    assert_eq!(
        result.err().context("archived write must fail")?.code(),
        "space.archived"
    );
    Ok(())
}

async fn verify_hold_commit_gate(fixture: &Fixture) -> anyhow::Result<()> {
    use lorebay_core::{SpaceHoldScope::Tenant, change_space_hold, change_space_hold_in};
    let (state, tenant) = (&fixture.state, &fixture.person.tenant_id);
    let hold = fixture.database.begin().await?;
    state
        .run_write_in_transaction(&hold, async |write| {
            change_space_hold_in(write, tenant, Tenant, Some(review_hold())).await
        })
        .await?;
    let timed = short_lock_transaction(fixture).await?;
    let attempt = async |write: &mut lorebay_core::Write<'_>| {
        create_task(write, &fixture.agent, SPACE, title("Review follow-up")).await
    };
    let blocked = state
        .run_write_in_transaction(&timed, attempt)
        .await
        .err()
        .context("write waits for the hold")?;
    assert!(blocked.to_string().contains("lock timeout"), "{blocked}");
    timed.rollback().await?;
    hold.commit().await?;
    let error = state
        .run_write(attempt)
        .await
        .err()
        .context("held write must fail")?;
    assert_eq!(error.code(), "space.held");
    change_space_hold(state, tenant, Tenant, None).await?;
    Ok(())
}

async fn short_lock_transaction(fixture: &Fixture) -> anyhow::Result<DatabaseTransaction> {
    let tx = fixture.database.begin().await?;
    use sea_orm::sea_query::Func;
    tx.query_one(
        &Query::select()
            .expr(Func::cust(Alias::new("set_config")).args([
                Expr::val("lock_timeout"),
                Expr::val("300ms"),
                Expr::val(true),
            ]))
            .to_owned(),
    )
    .await?;
    Ok(tx)
}
