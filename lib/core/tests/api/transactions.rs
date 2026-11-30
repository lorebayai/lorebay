use lorebay_lib_core::{
    WriteOperation, add_checkpoint, complete_agent_file, create_task, delete_agent_file,
    list_tasks, plan_task, prepare_agent_file_completion, read_space, register_agent_file,
    remove_orphaned_files,
};
use std::{sync::Arc, time::Duration};

use sea_orm::{SqliteTransactionMode, TransactionOptions, TransactionTrait};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::time::timeout;

use super::helpers::{
    Gates, SPACE, TIMEOUT, agent_file_input, backend_pid, complete, filters, finish_registration,
    new_space, page, register, target, title, with_postgres, with_sqlite,
};

const BEGIN_BLOCKED: Duration = Duration::from_millis(200);

#[tokio::test]
async fn run_write_in_transaction_leaves_no_writes_when_product_rolls_back() {
    with_postgres(async |fixture| {
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                new_space(write, &fixture.person, 1).await.unwrap();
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
                new_space(write, &fixture.person, 2).await?;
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
    with_postgres(async |fixture| {
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                let (_, space) = new_space(write, &fixture.person, 1).await?;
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
        let operations = [
            WriteOperation::CreateSpace,
            WriteOperation::CreateTask,
            WriteOperation::CreateTask,
        ];
        let people = [&fixture.person, &fixture.person, &fixture.agent];
        for ((record, operation), caller) in outcome.records.iter().zip(operations).zip(people) {
            let record = record.as_record();
            assert_eq!(record.operation, operation);
            let actual = record.caller.unwrap();
            assert_eq!(actual.person_id, caller.person_id);
            assert_eq!(actual.agent_name, caller.agent_name);
            assert_eq!(actual.tenant_id, caller.tenant_id);
            assert_eq!(record.space_id.as_deref(), Some(space.id.as_str()));
        }
        transaction.commit().await.unwrap();
        fixture
            .state
            .delete_committed_files(outcome.pending_deletions)
            .await;
        assert_eq!(fixture.storage.deletes(), 0);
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
            .len(),
            2
        );
        assert_eq!(fixture.read(planned).await.task.key, planned.key);
        assert_eq!(fixture.read(started).await.task.key, started.key);
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_preserves_files_until_product_commits() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Deferred deletion").await;
        let file = register(&fixture.state, &fixture.agent, &task).await;
        let location = fixture.storage.upload(&file, b"result");
        complete(&fixture.state, &fixture.agent, target(&task), &file.key)
            .await
            .unwrap();
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &file.key).await
            })
            .await
            .unwrap();
        assert!(fixture.storage.contains(&location, b"result"));
        assert_eq!(fixture.read(&task).await.files.len(), 1);
        transaction.rollback().await.unwrap();
        drop(outcome);
        assert!(fixture.storage.contains(&location, b"result"));
        assert_eq!(fixture.storage.deletes(), 0);
        assert_eq!(fixture.read(&task).await.files.len(), 1);
        fixture.storage.age();
        assert_eq!(
            remove_orphaned_files(&fixture.state).await.unwrap().removed,
            0
        );
        assert!(fixture.storage.contains(&location, b"result"));
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &file.key).await
            })
            .await
            .unwrap();
        assert!(fixture.storage.contains(&location, b"result"));
        transaction.commit().await.unwrap();
        assert!(fixture.read(&task).await.files.is_empty());
        assert!(fixture.storage.contains(&location, b"result"));
        fixture
            .state
            .delete_committed_files(outcome.pending_deletions)
            .await;
        assert!(!fixture.storage.contains(&location, b"result"));
        assert_eq!(fixture.storage.deletes(), 1);
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_keeps_files_when_post_commit_deletion_is_omitted() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Orphan recovery").await;
        let file = register(&fixture.state, &fixture.agent, &task).await;
        let location = fixture.storage.upload(&file, b"result");
        complete(&fixture.state, &fixture.agent, target(&task), &file.key)
            .await
            .unwrap();
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &file.key).await
            })
            .await
            .unwrap();
        transaction.commit().await.unwrap();
        drop(outcome);
        assert!(fixture.storage.contains(&location, b"result"));
        assert_eq!(fixture.storage.deletes(), 0);
        fixture.storage.age();
        assert_eq!(
            remove_orphaned_files(&fixture.state).await.unwrap().removed,
            1
        );
        assert!(!fixture.storage.contains(&location, b"result"));
    })
    .await;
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
                new_space(write, &fixture.person, 2).await.unwrap();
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
                new_space(write, &fixture.person, 2).await?;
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
