use lorebay_lib_core::{
    TaskError, WriteOperation, WriteOutcome, WriteScope, add_checkpoint, complete_agent_file,
    create_task, delete_agent_file, list_tasks, plan_task, prepare_agent_file_completion,
    register_agent_file, remove_orphaned_files, resolve_space,
};
use sea_orm::TransactionTrait;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use super::helpers::{
    Gates, SPACE, TIMEOUT, agent_file_input, backend_pid, complete, filters, page, register,
    target, title, with_postgres,
};

#[tokio::test]
async fn run_write_in_transaction_leaves_no_writes_when_product_rolls_back() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let transaction = fixture.database.begin().await.unwrap();
        let outcome: WriteOutcome<()> = fixture
            .state
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                plan_task(write, &fixture.person, SPACE, title("First")).await?;
                create_task(write, &fixture.agent, SPACE, title("Second")).await?;
                Ok::<_, TaskError>(())
            })
            .await
            .unwrap();
        assert_eq!(outcome.records.len(), 2);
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
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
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
async fn run_write_in_transaction_returns_records_for_each_operation() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                let planned = plan_task(write, &fixture.person, SPACE, title("Planned")).await?;
                let started = create_task(write, &fixture.agent, SPACE, title("Started")).await?;
                Ok::<_, TaskError>((planned, started))
            })
            .await
            .unwrap();
        let (planned, started) = &outcome.value;
        assert_eq!(planned.key, "TK-1");
        assert_eq!(started.key, "TK-2");
        assert_eq!(outcome.records.len(), 2);
        let space = resolve_space(&transaction, &fixture.person, SPACE)
            .await
            .unwrap();
        let people = [&fixture.person, &fixture.agent];
        for (record, caller) in outcome.records.iter().zip(people) {
            let record = record.as_record();
            assert_eq!(record.operation, WriteOperation::CreateTask);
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
        let tasks = list_tasks(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            filters(None),
        )
        .await
        .unwrap();
        assert_eq!(tasks.items.len(), 2);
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
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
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
        assert_eq!(remove_orphaned_files(&fixture.state).await.unwrap(), 0);
        assert!(fixture.storage.contains(&location, b"result"));
        let transaction = fixture.database.begin().await.unwrap();
        let outcome = fixture
            .state
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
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
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &file.key).await
            })
            .await
            .unwrap();
        transaction.commit().await.unwrap();
        drop(outcome);
        assert!(fixture.storage.contains(&location, b"result"));
        assert_eq!(fixture.storage.deletes(), 0);
        fixture.storage.age();
        assert_eq!(remove_orphaned_files(&fixture.state).await.unwrap(), 1);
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
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                complete_agent_file(write, &fixture.agent, target(&task), prepared).await?;
                register_agent_file(write, &fixture.agent, target(&task), agent_file_input()).await
            })
            .await
            .unwrap();
        assert_eq!(outcome.records.len(), 1);
        assert_eq!(
            outcome.records[0].operation,
            WriteOperation::RegisterAgentFile
        );
        transaction.rollback().await.unwrap();
        assert_eq!(fixture.read(&task).await.files.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn run_write_in_transaction_finishes_when_handed_transactions_overlap() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Existing task").await;
        let first_state = fixture.state.clone();
        let first_database = fixture.database.clone();
        let agent = fixture.agent.clone();
        let existing = task.clone();
        let (release, released) = oneshot::channel();
        let (reached, reached_receiver) = oneshot::channel();
        let first = tokio::spawn(async move {
            let transaction = first_database.begin().await.unwrap();
            let outcome = first_state
                .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                    create_task(write, &agent, SPACE, title("First transaction")).await?;
                    reached.send(()).unwrap();
                    released.await.unwrap();
                    let content = "First".to_owned().try_into().unwrap();
                    add_checkpoint(write, &agent, target(&existing), content).await
                })
                .await
                .unwrap();
            transaction.commit().await.unwrap();
            outcome
        });
        timeout(TIMEOUT, reached_receiver).await.unwrap().unwrap();
        let second_state = fixture.state.clone();
        let second_database = fixture.database.clone();
        let agent = fixture.agent.clone();
        let existing = task.clone();
        let (report, mut pids) = mpsc::unbounded_channel();
        let second = tokio::spawn(async move {
            let transaction = second_database.begin().await.unwrap();
            report.send(backend_pid(&transaction).await).unwrap();
            let outcome = second_state
                .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                    let content = "Second".to_owned().try_into().unwrap();
                    add_checkpoint(write, &agent, target(&existing), content).await?;
                    create_task(write, &agent, SPACE, title("Second transaction")).await
                })
                .await
                .unwrap();
            transaction.commit().await.unwrap();
            outcome
        });
        fixture
            .wait_for_lock(super::helpers::next_pid(&mut pids).await)
            .await;
        release.send(()).unwrap();
        let first = timeout(TIMEOUT, first).await.unwrap().unwrap();
        let second = timeout(TIMEOUT, second).await.unwrap().unwrap();
        assert_eq!(first.records.len(), 2);
        assert_eq!(second.records.len(), 2);
        assert_eq!(second.value.key, "TK-3");
        let read = fixture.read(&task).await;
        assert_eq!(read.scratchpad.unwrap().items.len(), 2);
    })
    .await;
}

#[tokio::test]
async fn run_write_finishes_when_handed_transaction_holds_space_counter() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Shared task").await;
        let transaction = fixture.database.begin().await.unwrap();
        let created = fixture
            .state
            .run_write_in_transaction(&transaction, WriteScope::Transaction, async |write| {
                create_task(write, &fixture.agent, SPACE, title("Counter lock")).await
            })
            .await
            .unwrap();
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
        let registration = tokio::spawn(async move {
            state
                .run_write(async |write| {
                    register_agent_file(write, &agent, target(&existing), agent_file_input()).await
                })
                .await
                .unwrap()
        });
        fixture
            .wait_for_lock(super::helpers::next_pid(&mut pids).await)
            .await;
        let checkpoint = fixture.state.run_write_in_transaction(
            &transaction,
            WriteScope::Transaction,
            async |write| {
                let content = "Task lock after counter".to_owned().try_into().unwrap();
                add_checkpoint(write, &fixture.agent, target(&task), content).await
            },
        );
        let checkpoint = timeout(TIMEOUT, checkpoint).await.unwrap().unwrap();
        transaction.commit().await.unwrap();
        assert_eq!(created.records.len(), 1);
        assert_eq!(checkpoint.records.len(), 1);
        let file = timeout(TIMEOUT, registration).await.unwrap().unwrap();
        let file = file.issue_upload(&fixture.state).await.unwrap();
        assert_eq!(file.key, "FL-1");
        assert_eq!(fixture.read(&task).await.scratchpad.unwrap().items.len(), 1);
    })
    .await;
}
