use lorebay_core::{
    AgentFileRegistered, Caller, CreatedTask, LibraryState, OperationWriteRecord, RecordRef, Refs,
    WriteOperation, WriteOutcome, WriteScope, add_checkpoint, complete_agent_file, create_task,
    delete_agent_file, delete_checkpoint, delete_task, list_tasks, plan_task,
    prepare_agent_file_completion, read_space, register_agent_file, remove_orphaned_files,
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
    Fixture, Gates, Pause, Records, SPACE, TIMEOUT, agent_file_input, assert_system_records,
    backend_pid, complete, filters, finish_registration, known_file_refs, new_space,
    observed_orphan_cleanup, page, register, target, title, with_postgres, with_sqlite,
};

const BEGIN_BLOCKED: Duration = Duration::from_millis(200);

#[tokio::test]
async fn run_write_in_transaction_leaves_no_writes_when_product_rolls_back() {
    with_postgres(async |fixture| {
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person).await.unwrap();
                create_task(write, &fixture.agent, SPACE, title("New space work")).await
            })
            .await
            .unwrap();
        assert_eq!(outcome.records.len(), 2);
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
            list_tasks(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                filters(None)
            )
            .await
            .unwrap()
            .items
            .is_empty()
        );
        assert_eq!(fixture.task("After rollback").await.key, "TK-1");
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
                create_task(write, &fixture.agent, "SPACE-2", title("Missing space")).await
            })
            .await;
        assert_eq!(outcome.unwrap_err().code(), "space.not_found");
        transaction.rollback().await.unwrap();
        let tasks = list_tasks(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            filters(None),
        )
        .await
        .unwrap();
        assert!(tasks.items.is_empty());
        assert_eq!(fixture.task("After failure").await.key, "TK-1");
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_rejects_caught_registration_error() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Existing task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person).await?;
                let error =
                    register_agent_file(write, &fixture.person, target(&task), agent_file_input())
                        .await
                        .unwrap_err();
                assert_eq!(error.code(), "auth.agent_required");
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
            read_space(&fixture.state, &fixture.person, "SPACE-2")
                .await
                .unwrap_err()
                .code(),
            "space.not_found"
        );
        assert!(fixture.read(&task).await.files.is_empty());
        assert_eq!(fixture.task("After refusal").await.key, "TK-2");
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_returns_records_for_each_operation() {
    with_postgres(async |fixture| ordered_records(fixture).await).await;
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
            let (_, space) = new_space(write, &fixture.person).await?;
            let planned = plan_task(write, &fixture.person, SPACE, title("Planned")).await?;
            let started = create_task(write, &fixture.agent, SPACE, title("Started")).await?;
            Ok::<_, anyhow::Error>((space, planned, started))
        })
        .await
        .unwrap();
    let (space, planned, started) = &outcome.value;
    assert_eq!(planned.key, "TK-1");
    assert_eq!(started.key, "TK-2");
    assert_eq!(outcome.records.len(), 3);
    assert!(records.lock().unwrap().is_empty());
    state
        .finish_write(
            transaction,
            &outcome.records,
            Some(outcome.pending_deletions),
        )
        .await
        .unwrap();
    assert_ordered_records(fixture, &records, &space.id).await;
    assert_eq!(fixture.storage.deletes(), 0);
    assert_committed_tasks(fixture, planned, started).await;
}

#[tokio::test]
async fn run_write_in_transaction_preserves_files_until_product_commits() {
    with_postgres(async |fixture| handed_files(fixture, fixture).await).await;
}

#[tokio::test]
async fn run_write_in_transaction_keeps_files_when_post_commit_deletion_is_omitted() {
    with_postgres(async |fixture| deletion_boundaries(fixture).await).await;
}

#[tokio::test]
async fn run_write_in_transaction_omits_record_when_completed_upload_is_reported_again() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("No duplicate record").await;
        let file = register(&fixture.state, &fixture.agent, &task).await;
        fixture.storage.upload(&file, b"result");
        complete(&fixture.state, &fixture.agent, target(&task), &file.key)
            .await
            .unwrap();
        let prepared =
            prepare_agent_file_completion(&fixture.state, &fixture.agent, target(&task), &file.key)
                .await
                .unwrap();
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                complete_agent_file(write, &fixture.agent, target(&task), prepared).await
            })
            .await
            .unwrap();
        assert!(outcome.records.is_empty());
        assert_eq!(
            outcome.value.into_result().unwrap().agent_file.key,
            file.key
        );
        transaction.commit().await.unwrap();
        fixture
            .state
            .delete_committed_files(outcome.pending_deletions)
            .await;
        assert_eq!(fixture.storage.deletes(), 0);
        assert_eq!(fixture.read(&task).await.files.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_finishes_when_handed_transactions_overlap() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let first_task = fixture.task("First task").await;
        let second_task = fixture.task("Second task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let first = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                register_agent_file(
                    write,
                    &fixture.agent,
                    target(&first_task),
                    agent_file_input(),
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
                    register_agent_file(write, &agent, target(&existing), agent_file_input()).await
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
        assert_eq!(first.key, "FL-1");
        assert_eq!(second.key, "FL-2");
        assert_eq!(fixture.read(&first_task).await.files[0].key, first.key);
        assert_eq!(fixture.read(&second_task).await.files[0].key, second.key);
    })
    .await;
}

#[tokio::test]
async fn run_write_finishes_when_handed_transaction_refuses_existing_task() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Shared task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let (report_pid, mut pids) = mpsc::unbounded_channel();
        let state = fixture.state_with(
            Gates {
                report_pid: Some(report_pid),
                ..Gates::default()
            },
            false,
        );
        let agent = fixture.agent.clone();
        let existing = task.clone();
        let (start, started) = oneshot::channel();
        let registration = tokio::spawn(async move {
            started.await.unwrap();
            state
                .run_write(async |write| {
                    register_agent_file(write, &agent, target(&existing), agent_file_input()).await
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
                let content = "Refused before task lock".to_owned().try_into().unwrap();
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
        let file = file.issue_upload(&fixture.state).await.unwrap();
        assert_eq!(file.key, "FL-1");
        assert!(
            fixture
                .read(&task)
                .await
                .scratchpad
                .unwrap()
                .items
                .is_empty()
        );
        assert_eq!(fixture.task("Counter restored").await.key, "TK-2");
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
                new_space(write, &fixture.person).await.unwrap();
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
            read_space(&fixture.state, &fixture.person, "SPACE-2")
                .await
                .unwrap_err()
                .code(),
            "space.not_found"
        );
        assert!(
            list_tasks(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                filters(None)
            )
            .await
            .unwrap()
            .items
            .is_empty()
        );
        assert_eq!(fixture.task("After refusal").await.key, "TK-1");
    })
    .await;
}

#[tokio::test]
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
                new_space(write, &fixture.person).await?;
                let task =
                    create_task(write, &fixture.agent, "SPACE-2", title("New space work")).await?;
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
            [WriteOperation::CreateSpace, WriteOperation::CreateTask]
        );
        let begin_started = Arc::new(Notify::new());
        let state = other.state_with(
            Gates {
                begin_started: Some(begin_started.clone()),
                ..Gates::default()
            },
            false,
        );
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
        let created = fixture.read_in_space("SPACE-2", &outcome.value).await;
        assert_eq!(created.task.title, "New space work");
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
    assert_eq!(committed[0].len(), 3);
    for ((record, (kind, id)), caller) in committed[0]
        .iter()
        .zip([("space", space_id), ("task", tasks[0]), ("task", tasks[1])])
        .zip([&fixture.person, &fixture.person, &fixture.agent])
    {
        assert_eq!(
            record.operation,
            if kind == "space" {
                WriteOperation::CreateSpace
            } else {
                WriteOperation::CreateTask
            }
        );
        let actual = record.caller.as_ref().unwrap();
        assert_eq!(actual.person_id, caller.person_id);
        assert_eq!(actual.agent_name, caller.agent_name);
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
        list_tasks(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            filters(None)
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

#[tokio::test]
async fn run_write_in_transaction_preserves_files_until_product_commits_sqlite() {
    with_sqlite(async |fixture, other| handed_files(fixture, other).await).await;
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
    let file = register(&fixture.state, &fixture.agent, &task).await;
    let location = fixture.storage.upload(&file, b"result");
    complete(&fixture.state, &fixture.agent, target(&task), &file.key)
        .await
        .unwrap();
    let presentation = lorebay_core::check_agent_file_download(&fixture.state, &location)
        .await
        .unwrap();
    assert_eq!(presentation.file_name, "report.txt");
    let (transaction, outcome) = pending_delete(fixture, &state, &task, &file.key).await;
    assert!(fixture.storage.contains(&location, b"result"));
    assert_eq!(observer.read(&task).await.files.len(), 1);
    transaction.rollback().await.unwrap();
    drop(outcome);
    assert!(records.lock().unwrap().is_empty());
    assert!(fixture.storage.contains(&location, b"result"));
    assert_eq!(fixture.storage.deletes(), 0);
    assert_eq!(fixture.read(&task).await.files.len(), 1);
    fixture.storage.age();
    assert_eq!(
        remove_orphaned_files(&fixture.state).await.unwrap().removed,
        0
    );
    assert!(fixture.storage.contains(&location, b"result"));
    reject_handed_file(fixture, &task, &file.key, &records).await;
    assert!(fixture.storage.contains(&location, b"result"));
    finish_handed_file(fixture, observer, &task, &file.key, &records).await;
    assert!(!fixture.storage.contains(&location, b"result"));
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies real checkpoint add/delete identity before file cleanup"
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
                "Checkpoint".to_owned().try_into().unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let row = fixture
        .database
        .query_one(
            Query::select()
                .columns([Alias::new("id"), Alias::new("task_id")])
                .from(Alias::new("space_checkpoint")),
        )
        .await
        .unwrap()
        .unwrap();
    let (space, tasks) = persisted_ids(fixture).await;
    assert_eq!(row.try_get_by_index::<Uuid>(1).unwrap(), tasks[0]);
    let mut expected = expected_ref("checkpoint", row.try_get_by_index(0).unwrap(), space);
    expected.outermost = Some(RecordRef::builder().kind("task").id(tasks[0]).build());
    state
        .run_write(async |write| {
            delete_checkpoint(write, &fixture.person, target(task), added.time).await
        })
        .await
        .unwrap();
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), 2);
    for (records, operation) in committed.iter().zip([
        WriteOperation::AddCheckpoint,
        WriteOperation::DeleteCheckpoint,
    ]) {
        assert_eq!(records[0].operation, operation);
        assert_eq!(records[0].refs.as_slice(), from_ref(&expected));
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario refuses the adapter commit while deletion bytes are pending"
)]
async fn reject_handed_file(fixture: &Fixture, task: &CreatedTask, key: &str, records: &Records) {
    let state = fixture.state_with(
        Gates {
            commit_error: Some("commit refused"),
            records: Some(records.clone()),
            ..Gates::default()
        },
        false,
    );
    let (transaction, outcome) = pending_delete(fixture, &state, task, key).await;
    let error = state
        .finish_write(
            transaction,
            &outcome.records,
            Some(outcome.pending_deletions),
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("commit refused"));
    assert_eq!(fixture.storage.deletes(), 0);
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
    let state = fixture.state_with(
        Gates {
            before_commit: Some(gate.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        },
        false,
    );
    let (transaction, outcome) = pending_delete(fixture, &state, task, key).await;
    let finish = tokio::spawn(async move {
        state
            .finish_write(
                transaction,
                &outcome.records,
                Some(outcome.pending_deletions),
            )
            .await
    });
    gate.reached().await;
    assert_eq!(fixture.storage.deletes(), 0);
    assert_eq!(observer.read(task).await.files.len(), 1);
    gate.release();
    finish.await.unwrap().unwrap();
    assert!(fixture.read(task).await.files.is_empty());
    assert_eq!(fixture.storage.deletes(), 1);
    assert_eq!(records.lock().unwrap().len(), 1);
}

fn expected_ref(kind: &str, id: Uuid, space: Uuid) -> Refs {
    Refs::builder()
        .space_id(Some(space))
        .record(Some(RecordRef::builder().kind(kind).id(id).build()))
        .build()
}

#[tokio::test]
async fn run_write_in_transaction_keeps_files_when_post_commit_deletion_is_omitted_sqlite() {
    with_sqlite(async |fixture, _| deletion_boundaries(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies all deletion boundaries with four uploads belonging to one task"
)]
async fn deletion_boundaries(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Deletion boundaries").await;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let mut files = Vec::new();
    for _ in 0..4 {
        let file = register(&state, &fixture.agent, &task).await;
        fixture.storage.upload(&file, b"result");
        complete(&state, &fixture.agent, target(&task), &file.key)
            .await
            .unwrap();
        files.push(file);
    }
    let expected = known_file_refs(fixture).await;
    records.lock().unwrap().clear();
    owned_and_omitted(fixture, &state, &task, &files).await;
    assert_file_deletions(&records, &expected[..2], &fixture.person);
    records.lock().unwrap().clear();
    let (result, queued) = observed_orphan_cleanup(fixture, &state).await;
    assert_eq!(result.removed, 1);
    assert!(
        !fixture
            .storage
            .contains(files[1].upload.url.expose(), b"result")
    );
    for file in &files[2..] {
        assert!(
            fixture
                .storage
                .contains(file.upload.url.expose(), b"result")
        );
    }
    assert_system_records(
        &records,
        &queued,
        (3, 2, 2),
        WriteOperation::RemoveOrphanedFiles,
        &[],
    );
    records.lock().unwrap().clear();
    state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await
        .unwrap();
    assert_eq!(fixture.storage.deletes(), 4);
    assert!(known_file_refs(fixture).await.is_empty());
    assert!(persisted_ids(fixture).await.1.is_empty());
    for file in &files {
        assert!(
            !fixture
                .storage
                .contains(file.upload.url.expose(), b"result")
        );
    }
    assert_task_deletions(&records, &expected[2..], &fixture.person);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario distinguishes owned deletion from a handed commit omitting byte deletion"
)]
async fn owned_and_omitted(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    files: &[AgentFileRegistered],
) {
    state
        .run_write(async |write| {
            delete_agent_file(write, &fixture.person, target(task), &files[0].key).await
        })
        .await
        .unwrap();
    assert_eq!(fixture.storage.deletes(), 1);
    assert!(
        !fixture
            .storage
            .contains(files[0].upload.url.expose(), b"result")
    );
    assert_eq!(fixture.read(task).await.files.len(), 3);
    let (transaction, outcome) = pending_delete(fixture, state, task, &files[1].key).await;
    assert!(
        fixture
            .storage
            .contains(files[1].upload.url.expose(), b"result")
    );
    state
        .finish_write(transaction, &outcome.records, None)
        .await
        .unwrap();
    drop(outcome);
    assert!(
        fixture
            .storage
            .contains(files[1].upload.url.expose(), b"result")
    );
    assert_eq!(fixture.storage.deletes(), 1);
    assert_eq!(fixture.read(task).await.files.len(), 2);
    fixture.storage.age();
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario compares both deletion commits to the actual database file identities"
)]
fn assert_file_deletions(records: &Records, expected: &[(String, Refs)], caller: &Caller) {
    let operation = WriteOperation::DeleteAgentFile;
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), 2);
    for (records, (tenant, refs)) in committed.iter().zip(expected) {
        assert_eq!(records.len(), 1);
        assert_deletion(&records[0], operation, tenant, refs, caller);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario requires the task and every remaining file in the same owned commit"
)]
fn assert_task_deletions(records: &Records, expected: &[(String, Refs)], caller: &Caller) {
    let operation = WriteOperation::DeleteTask;
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), 1);
    let records = &committed[0];
    assert_eq!(records.len(), 3);
    let mut expected: Vec<_> = expected.iter().collect();
    expected.sort_by_key(|(_, refs)| refs.record.as_ref().unwrap().id);
    let (tenant, file) = expected[0];
    let task = Refs::builder()
        .space_id(file.space_id)
        .record(file.outermost.clone())
        .build();
    assert_deletion(&records[0], operation, tenant, &task, caller);
    for (record, (tenant, refs)) in records[1..].iter().zip(expected) {
        assert_deletion(record, operation, tenant, refs, caller);
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies actor attribution on every record in a multi-file commit"
)]
fn assert_deletion(
    record: &OperationWriteRecord,
    operation: WriteOperation,
    tenant: &str,
    refs: &Refs,
    expected: &Caller,
) {
    assert_eq!(record.operation, operation);
    assert_eq!(record.scope, WriteScope::Tenant(tenant.to_owned()));
    assert_eq!(record.refs.as_slice(), from_ref(refs));
    let caller = record.caller.as_ref().unwrap();
    assert_eq!(caller.person_id, expected.person_id);
    assert_eq!(caller.agent_name, expected.agent_name);
    assert_eq!(caller.tenant_id, expected.tenant_id);
}
