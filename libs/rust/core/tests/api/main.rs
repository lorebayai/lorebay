use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use lorebay_core::{
    AcceptTaskInput, Caller, CheckpointBody, CheckpointHeadline, ConfidenceLevel, CreatedTask,
    DecisionInput, DeclineTaskInput, FileContentRead, LibraryState, NewAgentFileStore,
    NewCheckpoint, NewSpace, OpenNoteInput, OpenNoteKind, PageOptions, PersonDetails,
    REQUEST_CREATED, REQUEST_RESOLVED, ResultConfidence, ResultDeliverable, ResultSection,
    ReturnTaskInput, ReviewTaskInput, ReviewerRef, Space, SpaceChanges, SpaceError, SpaceIdentity,
    SpaceInputError, SpaceRole, States, TASK_ACCEPTED, TASK_DECLINED, TASK_FINISHED,
    TASK_ITEM_VERIFIED, TASK_RETURNED, TASK_REVIEW_ASKED, TaskChanges, TaskDeclineReason,
    TaskEnding, TaskError, TaskFilterError, TaskFinishInput, TaskGroup, TaskGroupQuery,
    TaskInclude, TaskKeyword, TaskNote, TaskOutline, TaskOutlineContent, TaskOutlineInput,
    TaskReason, TaskResultDraft, TaskResultInput, TaskReturnTag, TaskReviewState, TaskState,
    TaskTarget, TaskTextError, TaskTitle, TenantKind, TombstoneDeliverableRole,
    VerifiedAgentOutcome, VerifiedItemInput, VerifiedItemState, VerifyTaskInput, WriteOperation,
    accept_task, add_checkpoint, add_person, add_space_member, cancel_task, change_space,
    change_task, claim_task, create_space, create_space_for_agent, create_task, decline_task,
    delete_task, finish_task, list_namespace_tasks, list_task_groups, plan_task,
    read_agent_file_content, read_agent_session_start_tasks, read_space,
    read_space_knowledge_part5, read_task, read_task_by_id, read_task_outline, read_task_results,
    remove_person, resolve_space, return_task, review_task, start_agent_file_store, verify_task,
};
use lorebay_http::PageSizes;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use tokio::sync::{Barrier, mpsc};
use tokio::{task::yield_now, time::timeout};

use crate::request_reads::RequestReadExt;
use events::harness::event;
use helpers::{
    Gates, POSTGRES_CONNECTIONS, Pause, Records, RefuseRead, SPACE, agent_file_input, append,
    complete as complete_agent_file, delete as remove_file_version, filters, new_task, next_pid,
    now_millis, page, put, register, spawn_completion, target, wait_until_after, with_postgres,
    with_sqlite,
};

#[expect(
    clippy::unwrap_used,
    reason = "integration fixture assertions must fail the scenario"
)]
mod agent_file_stores;
#[expect(
    clippy::unwrap_used,
    reason = "agent status scenario setup and outcome assertions"
)]
mod agent_status;
#[expect(
    clippy::unwrap_used,
    reason = "change-index scenario setup and outcome assertions"
)]
mod catch_up;
#[expect(
    clippy::unwrap_used,
    reason = "checkpoint snapshot scenario assertions must fail the test"
)]
mod checkpoint_results;
#[expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "assertion failures fail the comment scenario"
)]
mod comments;
#[expect(
    clippy::unwrap_used,
    reason = "scenario setup and outcome assertions must fail the test"
)]
mod declined_duplicates;
#[expect(
    clippy::unwrap_used,
    reason = "this integration target uses fixture assertions that must fail the scenario"
)]
mod events;
#[expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "export scenario setup and outcome assertions must fail the test"
)]
mod exports;
#[expect(clippy::unwrap_used, reason = "goal scenarios assert API outcomes")]
mod goals;
#[expect(
    clippy::expect_used,
    clippy::panic,
    clippy::print_stderr,
    clippy::unwrap_used,
    reason = "this integration target uses fixture assertions that must fail the scenario"
)]
mod helpers;
#[expect(
    clippy::unwrap_used,
    reason = "hidden-text scenario setup and assertions must fail the test"
)]
mod hidden_text;
mod host_checks;
#[expect(
    clippy::unwrap_used,
    reason = "isolation assertions fail the API scenario"
)]
mod isolation;
#[expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "integration fixture assertions must fail the scenario"
)]
mod knowledge;
#[expect(
    clippy::panic,
    clippy::unwrap_used,
    reason = "integration fixture assertions must fail the scenario"
)]
mod knowledge_health;
#[expect(
    clippy::unwrap_used,
    reason = "scenario setup and outcome assertions must fail the test"
)]
mod latest_results;
mod person_requests;
#[expect(
    clippy::unwrap_used,
    reason = "personal context assertions fail the scenario"
)]
mod personal_context;
#[expect(clippy::unwrap_used, reason = "pin assertions fail the API scenario")]
mod pins;
mod request_reads;
#[expect(
    clippy::unwrap_used,
    reason = "assertion failures fail the name index scenarios"
)]
mod search;
#[expect(
    clippy::unwrap_used,
    reason = "assertion failures fail the deletion scenarios"
)]
mod space_delete;
#[expect(
    clippy::unwrap_used,
    reason = "assertion failures fail the hold scenarios"
)]
mod space_hold;
#[expect(
    clippy::unwrap_used,
    reason = "assertion failures fail the layout scenarios"
)]
mod space_layout;
#[expect(
    clippy::unwrap_used,
    reason = "assertion failures fail the leave scenarios"
)]
mod space_leave;
mod task_claims;
#[expect(
    clippy::unwrap_used,
    reason = "task link scenario setup and assertions must fail the test"
)]
mod task_links;
#[expect(
    clippy::unwrap_used,
    reason = "task offer scenario setup and assertions must fail the test"
)]
mod task_offers;
#[expect(
    clippy::unwrap_used,
    reason = "outline scenarios assert recorded task data"
)]
mod task_outline;
mod task_passages;
#[expect(
    clippy::unwrap_used,
    reason = "tenant foreign-key assertions fail the scenario"
)]
mod tenant_foreign_keys;
mod tenants;
#[expect(
    clippy::unwrap_used,
    reason = "text ceiling assertions fail the scenario"
)]
mod text_ceilings;
mod transactions;
mod vendors;
#[expect(
    clippy::unwrap_used,
    reason = "integration fixture assertions must fail the scenario"
)]
mod view_choices;

fn assert_result_text_guards() {
    assert!(matches!(
        TaskResultInput::try_new(
            TaskResultDraft::builder()
                .next(Some("Bad\0result".to_owned()))
                .build()
        ),
        Err(TaskError::Text {
            field: "result.next",
            error: TaskTextError::NulByte
        })
    ));
    assert!(matches!(
        TaskResultInput::try_new(
            TaskResultDraft::builder()
                .headline(Some("Bad\0headline".to_owned()))
                .build()
        ),
        Err(TaskError::Text {
            field: "result.headline",
            error: TaskTextError::NulByte
        })
    ));
    assert!(matches!(
        TaskResultInput::try_new(TaskResultDraft::default()),
        Err(TaskError::Validation {
            field: "result",
            code: "required",
            ..
        })
    ));
    assert!(matches!(
        TaskResultInput::try_new(
            TaskResultDraft::builder()
                .open(vec![
                    OpenNoteInput::builder()
                        .kind(OpenNoteKind::Note)
                        .text("Note")
                        .if_happens(Some("Unexpected".to_owned()))
                        .build()
                ])
                .build()
        ),
        Err(TaskError::Validation {
            field: "result.open",
            code: "invalid",
            ..
        })
    ));
}

#[tokio::test]
async fn create_space_for_agent_refuses_agent_name_over_100_characters() {
    with_sqlite(async |fixture, _| {
        let mut agent = fixture.agent.clone();
        agent.agent.as_mut().unwrap().name = "a".repeat(101);
        let input = NewSpace::new("Team".to_owned(), None).unwrap();

        let refused = create_space_for_agent(&fixture.state, &agent, input, false).await;

        assert!(matches!(
            refused,
            Err(SpaceError::Input(SpaceInputError::TooManyChars(
                "agent_name",
                lorebay_core::OverLimit {
                    actual: 101,
                    limit: 100
                }
            )))
        ));
    })
    .await;
}

#[tokio::test]
async fn create_task_assigns_distinct_keys_when_created_concurrently() {
    let checks = [
        ("title", TaskTitle::try_from("Bad\0title".to_owned()).err()),
        (
            "checkpoint headline",
            CheckpointHeadline::try_from("Bad\0checkpoint".to_owned()).err(),
        ),
        (
            "checkpoint body",
            CheckpointBody::try_from("Bad\0checkpoint".to_owned()).err(),
        ),
        (
            "keyword",
            TaskKeyword::try_from("Bad\0keyword".to_owned()).err(),
        ),
    ];
    assert!(
        checks
            .iter()
            .all(|(_, error)| matches!(error, Some(TaskTextError::NulByte))),
        "{checks:?}"
    );
    assert_result_text_guards();

    with_postgres(async |fixture| {
        fixture.space().await;
        let barrier = Barrier::new(POSTGRES_CONNECTIONS);
        let tasks = join_all((0..POSTGRES_CONNECTIONS).map(|number| {
            let barrier = &barrier;
            async move {
                barrier.wait().await;
                new_task(&fixture.state, &fixture.agent, &format!("Task {number}")).await
            }
        }))
        .await;
        assert_consecutive(tasks.into_iter().map(|task| task.key), "T");
        let listed = list_task_groups(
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
        assert_consecutive(listed.items.into_iter().map(|task| task.key), "T");
        let groups = listed.groups.as_deref().unwrap();
        assert!(groups.iter().all(|group| group.next_cursor.is_none()));
        assert_eq!(
            groups.iter().map(|group| group.count).sum::<u64>(),
            POSTGRES_CONNECTIONS as u64
        );
    })
    .await;
}

#[tokio::test]
async fn start_agent_file_store_shares_a_key_for_concurrent_same_name_starts() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let tasks = join_all(
            (0..5).map(|number| async move { fixture.task(&format!("Task {number}")).await }),
        )
        .await;
        let barrier = Barrier::new(POSTGRES_CONNECTIONS);
        let registrations = join_all((0..POSTGRES_CONNECTIONS).map(|number| {
            let task = &tasks[number % tasks.len()];
            let barrier = &barrier;
            async move {
                barrier.wait().await;
                (
                    task,
                    register(&fixture.state, &fixture.streams, &fixture.agent, task).await,
                )
            }
        }))
        .await;
        assert_eq!(
            registrations
                .iter()
                .map(|(_, item)| &item.id)
                .collect::<BTreeSet<_>>()
                .len(),
            6
        );
        assert!(registrations.iter().all(|(_, item)| item.version.is_none()));
        assert_eq!(registrations[0].1.file_id, registrations[5].1.file_id);
        for (task, item) in registrations {
            put(fixture, &item, b"result").await;
            complete_agent_file(
                &fixture.state,
                &fixture.streams,
                &fixture.agent,
                target(task),
                &item.id,
            )
            .await
            .unwrap();
        }
        let mut keys = Vec::new();
        for task in tasks {
            let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
                .await
                .unwrap();
            keys.extend(read.files.into_iter().map(|agent_file| agent_file.key));
        }
        assert_eq!(
            keys.into_iter().collect::<BTreeSet<_>>(),
            (1..=5).map(|number| format!("F-{number}")).collect()
        );
    })
    .await;
}

#[tokio::test]
async fn add_checkpoint_fails_when_task_ends_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Close with append waiting").await;
        let held = Pause::default();
        let closer = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let issuer = fixture.agent.clone();
        let closing = task.clone();
        let close = tokio::spawn(async move {
            closer
                .run_write(async |write| {
                    finish_task(write, &issuer, target(&closing), ended()).await
                })
                .await
        });
        held.reached().await;

        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let appender = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let writer = fixture.agent.clone();
        let appending = task.clone();
        let append = tokio::spawn(async move {
            appender
                .run_write(async |write| {
                    let content = NewCheckpoint {
                        spend: None,
                        headline: "After closure".to_owned().try_into().unwrap(),
                        body: None,
                        steps: None,
                        result: None,
                    };
                    add_checkpoint(write, &writer, target(&appending), content).await
                })
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(
            close.await.unwrap().unwrap().read.task.state,
            TaskState::Done
        );
        let error = append.await.unwrap().unwrap_err();
        assert_eq!(error.code(), "task.state_invalid");
        let read = read_task(
            &fixture.state,
            &fixture.person,
            SPACE,
            &task.key,
            Some(TaskInclude::Outline(page())),
        )
        .await
        .unwrap();
        assert_eq!(read.task.state, TaskState::Done);
        assert!(read.outline.unwrap().items.is_empty());
    })
    .await;
}

#[tokio::test]
async fn report_agent_file_keeps_last_activity_when_checkpoint_is_newer() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Completion and newer checkpoint").await;
        let agent_file = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
        put(fixture, &agent_file, b"result").await;
        let complete_pause = Pause::default();
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let completion_state = fixture.state_with(Gates {
            before_begin: Some(complete_pause.gate()),
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let agent = fixture.agent.clone();
        let completing = task.clone();
        let streams = fixture.streams.clone();
        let complete = tokio::spawn(async move {
            complete_agent_file(
                &completion_state,
                &streams,
                &agent,
                target(&completing),
                &agent_file.id,
            )
            .await
        });
        complete_pause.reached().await;
        let older = now_millis();
        wait_until_after(older).await;

        let checkpoint_pause = Pause::default();
        let checkpoint_state = fixture.state_with(Gates {
            before_commit: Some(checkpoint_pause.gate()),
            ..Gates::default()
        });
        let agent = fixture.agent.clone();
        let appending = task.clone();
        let checkpoint = tokio::spawn(async move {
            append(&checkpoint_state, &agent, &appending, "Newer checkpoint").await
        });
        checkpoint_pause.reached().await;
        complete_pause.release();
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        checkpoint_pause.release();
        let checkpoint = checkpoint.await.unwrap();
        assert!(checkpoint.checkpoint.at > older);
        assert_eq!(complete.await.unwrap().unwrap().agent_file.size, Some(6));
        let read = fixture.read(&task).await;
        assert_eq!(read.task.last_activity_at, checkpoint.checkpoint.at);
        assert_eq!(read.files.len(), 1);
    })
    .await;
}

#[test]
fn validate_task_filters_fails_when_name_holds_nul_byte() {
    for field in ["person", "agent"] {
        let mut input = filters(None);
        if field == "person" {
            input.person = Some("Bad\0person".to_owned());
        } else {
            input.agent = Some("Bad\0agent".to_owned());
        }
        let error = input.validate().unwrap_err();
        assert_eq!(error.field(), field);
        assert!(matches!(error, TaskFilterError::NulByte(f) if f == field));
    }
}

#[tokio::test]
async fn list_tasks_matches_keyword_in_every_field_without_accents() {
    with_postgres(async |fixture| assert_accented_fields_match(fixture).await).await;
    with_sqlite(async |fixture, _| assert_accented_fields_match(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "valid test structured result draft fixture"
)]
fn accented_result_input() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("\u{00C5}ngstr\u{00F6}m".to_owned()))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Jos\u{00E9}")
                    .reason(Some("Dvo\u{0159}\u{00E1}k".to_owned()))
                    .alternatives_ruled_out(Some("\u{0160}koda".to_owned()))
                    .dead_ends(Some("Troms\u{00F8}".to_owned()))
                    .build(),
            ])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("\u{0130}stanbul")
                    .evidence(Some("Krak\u{00F3}w".to_owned()))
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
            ])
            .open(vec![
                OpenNoteInput::builder()
                    .kind(OpenNoteKind::WatchFor)
                    .text("Z\u{00FC}rich")
                    .if_happens(Some("Gda\u{0144}sk".to_owned()))
                    .build(),
            ])
            .next(Some("Ma\u{00F1}ana".to_owned()))
            .confidence(Some(
                ResultConfidence::builder()
                    .level(ConfidenceLevel::Medium)
                    .reason("\u{017B}ubr")
                    .build(),
            ))
            .build(),
    )
    .unwrap()
}

async fn assert_accented_fields_match(fixture: &helpers::Fixture) {
    fixture.space().await;
    let filled = fixture.task("\u{0141}\u{00F3}d\u{017A}").await;
    let changes = TaskChanges::builder().result(accented_result_input());
    change_keyword_task(fixture, &filled, changes.build()).await;
    // "é" folds to "e", so it also finds the José in the first task.
    fixture.task("\u{00C9}").await;
    for keyword in [
        "lodz", "angstrom", "manana", "zubr", "jose", "dvorak", "skoda", "tromso", "istanbul",
        "krakow", "zurich", "gdansk",
    ] {
        assert_keyword_finds(fixture, keyword, &["T-1"]).await;
    }
    assert_keyword_finds(fixture, "\u{00E9}", &["T-1", "T-2"]).await;
}

#[tokio::test]
async fn list_tasks_matches_keyword_characters_literally() {
    with_postgres(async |fixture| assert_keyword_characters(fixture).await).await;
    with_sqlite(async |fixture, _| assert_keyword_characters(fixture).await).await;
}

async fn assert_keyword_characters(fixture: &helpers::Fixture) {
    fixture.space().await;
    fixture
        .task("Plan \u{4E2D}\u{6587}\u{62A5}\u{544A} a%_b\\")
        .await;
    fixture
        .task("Memo \u{65E5}\u{672C}\u{8A9E}\u{30E1}\u{30E2} axxb/")
        .await;
    fixture.task("Note \u{D55C}\u{AD6D}\u{C5B4}").await;
    for (keyword, expected) in [
        ("\u{6587}", "T-1"),
        ("\u{6587}\u{62A5}", "T-1"),
        ("\u{672C}", "T-2"),
        ("\u{672C}\u{8A9E}", "T-2"),
        ("\u{AD6D}", "T-3"),
        ("\u{AD6D}\u{C5B4}", "T-3"),
        ("a%_b\\", "T-1"),
        ("%", "T-1"),
        ("_", "T-1"),
        ("\\", "T-1"),
    ] {
        assert_keyword_finds(fixture, keyword, &[expected]).await;
    }
    // A zero-width space folds to nothing and a lone acute accent to a space.
    for keyword in ["\u{200B}", "\u{00B4}"] {
        assert_keyword_finds(fixture, keyword, &[]).await;
    }
}

#[tokio::test]
async fn list_tasks_matches_keyword_in_changed_text_only() {
    with_postgres(async |fixture| assert_changed_text_matches(fixture).await).await;
    with_sqlite(async |fixture, _| assert_changed_text_matches(fixture).await).await;
}

#[expect(clippy::unwrap_used, reason = "scenario setup must succeed")]
async fn assert_changed_text_matches(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("\u{00D6}land").await;
    let draft = |headline: &str| finish_done_input(headline).result;
    let first = TaskChanges::builder().result(draft("\u{00C5}ngstr\u{00F6}m"));
    change_keyword_task(fixture, &task, first.build()).await;
    let title: TaskTitle = "\u{017B}ubr".to_owned().try_into().unwrap();
    let second = TaskChanges::builder()
        .title(Some(title))
        .result(draft("Dvo\u{0159}\u{00E1}k"));
    change_keyword_task(fixture, &task, second.build()).await;
    for keyword in ["zubr", "dvorak"] {
        assert_keyword_finds(fixture, keyword, &["T-1"]).await;
    }
    for keyword in ["oland", "angstrom"] {
        assert_keyword_finds(fixture, keyword, &[]).await;
    }
    finish_and_reopen(fixture, &task, "Z\u{00FC}rich").await;
    assert_keyword_finds(fixture, "zurich", &["T-1"]).await;
}

#[expect(clippy::unwrap_used, reason = "scenario setup must succeed")]
async fn finish_and_reopen(fixture: &helpers::Fixture, task: &CreatedTask, headline: &str) {
    let finish = finish_done_input(headline);
    fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), finish).await)
        .await
        .unwrap();
    let returned = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Again".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| return_task(write, &fixture.person, target(task), returned).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| claim_task(write, &fixture.agent, target(task)).await)
        .await
        .unwrap();
}

#[expect(clippy::unwrap_used, reason = "scenario setup must succeed")]
async fn change_keyword_task(fixture: &helpers::Fixture, task: &CreatedTask, changes: TaskChanges) {
    fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, target(task), changes).await)
        .await
        .unwrap();
}

#[expect(clippy::unwrap_used, reason = "keyword readback must succeed")]
async fn assert_keyword_finds(fixture: &helpers::Fixture, keyword: &str, expected: &[&str]) {
    let listed = list_task_groups(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        TaskGroupQuery {
            filters: filters(Some(keyword)),
            group: None,
            without_prompt: false,
        },
    )
    .await
    .unwrap();
    let keys: BTreeSet<String> = listed.items.into_iter().map(|item| item.key).collect();
    let expected: BTreeSet<String> = expected.iter().map(|key| (*key).to_owned()).collect();
    assert_eq!(keys, expected, "{keyword:?}");
}

#[tokio::test]
async fn delete_task_keeps_rows_and_files_when_product_rolls_back() {
    with_postgres(assert_comment_delete_rollback).await;
}

#[tokio::test]
async fn delete_task_keeps_rows_and_files_when_product_rolls_back_sqlite() {
    helpers::with_sqlite(async |fixture, _| assert_comment_delete_rollback(fixture).await).await;
}

#[expect(
    clippy::too_many_lines,
    reason = "the same rollback protects the task, files, and comments"
)]
#[expect(
    clippy::unwrap_used,
    reason = "fixture assertions must fail the rollback scenario"
)]
async fn assert_comment_delete_rollback(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("Rolled back task deletion").await;
    let id = task.task_id.expose();
    let title = helpers::title("Queued child");
    let child = fixture
        .state
        .run_write(async |write| plan_task(write, &fixture.agent, SPACE, id, title).await)
        .await
        .unwrap();
    let checkpoint = append(&fixture.state, &fixture.agent, &task, "Kept").await;
    let registration = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
    let agent_file = helpers::finish_registration(fixture, &task, registration).await;
    let thread = lorebay_core::CommentTarget {
        space: SPACE,
        record: lorebay_core::CommentRecordRef::File(&agent_file.key),
    };
    helpers::add_test_comment(fixture, thread).await;

    let outcome: anyhow::Result<()> = fixture
        .state
        .run_write(async |write| {
            delete_task(write, &fixture.person, target(&task)).await?;
            anyhow::bail!("product deliberately abandoned the write");
        })
        .await;
    assert_eq!(
        outcome.unwrap_err().to_string(),
        "product deliberately abandoned the write"
    );

    let read = read_task(
        &fixture.state,
        &fixture.person,
        SPACE,
        &task.key,
        Some(TaskInclude::Outline(page())),
    )
    .await
    .unwrap();
    let parent = fixture.read(&child).await.task.parent.unwrap();
    assert_eq!(parent.task_id.expose(), task.task_id.expose());
    assert_eq!(read.task.key, task.key);
    let outline = read.outline.unwrap();
    assert_eq!(outline.items[0].at, checkpoint.checkpoint.at);
    assert_eq!(outline.items[0].headline, "Kept");
    assert_eq!(read.files[0].key, agent_file.key);
    let content = read_agent_file_content(
        &fixture.state,
        &fixture.streams,
        &fixture.person,
        FileContentRead {
            space: SPACE,
            key: &agent_file.key,
            range: None,
            version: None,
        },
    )
    .await
    .unwrap();
    assert_eq!(agent_file_stores::support::bytes(content).await, b"result");

    assert_eq!(helpers::test_comment_count(fixture, thread).await, 1);
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await
        .unwrap();
    let error = lorebay_core::list_comments(&fixture.state, &fixture.person, thread, page())
        .await
        .unwrap_err();
    assert!(matches!(error, lorebay_core::CommentError::NotFound));
}

#[tokio::test]
async fn get_task_fails_as_not_found_when_space_has_another_tenant() {
    with_postgres(async |fixture| task_tenant_boundary(fixture).await).await;
}

#[tokio::test]
async fn get_task_fails_as_not_found_when_space_has_another_tenant_sqlite() {
    helpers::with_sqlite(async |fixture, _| task_tenant_boundary(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts public task access results"
)]
async fn task_tenant_boundary(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("Keep tenant private").await;
    let space = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    tenants::create(fixture, helpers::OTHER_TENANT_ID, "Other", "other-org")
        .await
        .unwrap();
    let outside = Caller {
        tenant_id: helpers::OTHER_TENANT_ID.to_owned(),
        ..fixture.agent.clone()
    };
    for (space, key) in [
        (SPACE, task.key.as_str()),
        (space.id.as_str(), task.task_id.expose().as_str()),
    ] {
        let read = read_task(&fixture.state, &outside, space, key, None)
            .await
            .unwrap_err();
        assert_eq!(read.code(), "space.not_found");
    }
    let read = read_task_by_id(&fixture.state, &outside, task.task_id.expose(), None)
        .await
        .unwrap_err();
    assert_eq!(read.code(), "task.not_found");
    let write = fixture
        .state
        .run_write(async |write| finish_task(write, &outside, target(&task), ended()).await)
        .await
        .unwrap_err();
    assert_eq!(write.code(), "task.not_found");
    let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap();
    assert_eq!(read.task.state, TaskState::Working);
    assert_task_list_policy(fixture, &space.id).await;
    assert_task_space_reads(fixture, &task).await;
    assert_namespace_task_batches(fixture).await.unwrap();
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts public list policy outcomes"
)]
async fn assert_task_list_policy(fixture: &helpers::Fixture, space: &str) {
    for caller in [&fixture.person, &fixture.agent] {
        let visible = list_namespace_tasks(&fixture.state, caller, page())
            .await
            .unwrap();
        assert_eq!(visible.items.len(), 1);
        for space_id in [Some(space.to_owned()), None] {
            let state = fixture.state_with(Gates {
                caller_policy: Some(Arc::new(RefuseRead {
                    operation: "list_tasks",
                    space_id: space_id.clone(),
                })),
                ..Gates::default()
            });
            assert_eq!(
                list_task_groups(
                    &state,
                    caller,
                    SPACE,
                    page(),
                    TaskGroupQuery {
                        filters: filters(None),
                        group: None,
                        without_prompt: false
                    },
                )
                .await
                .unwrap_err()
                .code(),
                "test.read_refused"
            );
            let namespace = list_namespace_tasks(&state, caller, page()).await;
            if space_id.is_some() {
                let namespace = namespace.unwrap();
                assert!(namespace.items.is_empty() && namespace.next_cursor.is_none());
            } else {
                assert_eq!(namespace.unwrap_err().code(), "test.read_refused");
            }
        }
    }
    assert_session_start_policy(fixture, space).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts public session-start policy outcomes"
)]
async fn assert_session_start_policy(fixture: &helpers::Fixture, space: &str) {
    for space_id in [Some(space.to_owned()), None] {
        let list_refused = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "list_tasks",
                space_id: space_id.clone(),
            })),
            ..Gates::default()
        });
        let session = read_agent_session_start_tasks(&list_refused, &fixture.agent)
            .await
            .unwrap();
        assert_eq!(session.tasks.len(), 1);
        assert_eq!(session.more.tasks, 0);

        let start_refused = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_session_start",
                space_id: space_id.clone(),
            })),
            ..Gates::default()
        });
        let session = read_agent_session_start_tasks(&start_refused, &fixture.agent).await;
        if space_id.is_some() {
            let session = session.unwrap();
            assert!(session.tasks.is_empty() && session.more.tasks == 0);
        } else {
            assert_eq!(session.unwrap_err().code(), "test.read_refused");
        }

        let part5_list_refused = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "list_knowledge",
                space_id: space_id.clone(),
            })),
            ..Gates::default()
        });
        let part5 = read_space_knowledge_part5(&part5_list_refused, &fixture.agent, space)
            .await
            .unwrap();
        assert_eq!(part5.space.id, space);
        let part5_start_refused = fixture.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_session_start",
                space_id,
            })),
            ..Gates::default()
        });
        assert_eq!(
            read_space_knowledge_part5(&part5_start_refused, &fixture.agent, space)
                .await
                .unwrap_err()
                .code(),
            "test.read_refused"
        );
    }
}

async fn assert_namespace_task_batches(fixture: &helpers::Fixture) -> anyhow::Result<()> {
    use sea_orm::sea_query::ExprTrait;
    let (state, person) = (&fixture.state, &fixture.person);
    let before = list_namespace_tasks(state, person, page()).await?;
    let mut expected = BTreeSet::from([before.items[0].summary.task_id.expose().clone()]);
    let mut newest = String::new();
    let mut latest_spaces = Vec::new();
    for number in 0..500 {
        let agent = fixture
            .agent_named(person, &format!("Worker {number}"))
            .await;
        let input = NewSpace::new(format!("Batch {number}"), None)?;
        let space = create_space_for_agent(state, &agent, input, false).await?;
        wait_until_after(now_millis()).await;
        let task = state
            .run_write(async |write| {
                create_task(write, &agent, &space.space.id, helpers::title("Work")).await
            })
            .await?;
        if number >= 498 {
            latest_spaces.push(uuid::Uuid::parse_str(&space.space.id)?);
        }
        newest = task.task_id.expose().clone();
        assert!(expected.insert(newest.clone()));
    }
    let second = Utc::now().timestamp() + 1;
    for (space, nanos) in latest_spaces.into_iter().zip([123_200_000, 123_800_000]) {
        let activity = DateTime::from_timestamp(second, nanos)
            .ok_or_else(|| anyhow::anyhow!("invalid activity time"))?;
        fixture
            .database
            .execute(
                &Query::update()
                    .table(Alias::new("space_task"))
                    .value(Alias::new("last_activity_at"), activity)
                    .and_where(Expr::col(Alias::new("space_id")).eq(space))
                    .to_owned(),
            )
            .await?;
    }
    let sized = |size, cursor| PageOptions::new(Some(size), cursor, PageSizes::default());
    let first = list_namespace_tasks(state, person, sized(1, None)?).await?;
    assert_eq!(first.items[0].summary.task_id.expose(), &newest);
    let mut actual = BTreeSet::from([newest]);
    let mut previous = first.items[0].summary.last_activity_at;
    let mut cursor = first.next_cursor;
    while let Some(next) = cursor {
        let page = list_namespace_tasks(state, person, sized(100, Some(next))?).await?;
        for item in page.items {
            assert!(item.summary.last_activity_at <= previous);
            previous = item.summary.last_activity_at;
            assert!(actual.insert(item.summary.task_id.expose().clone()));
        }
        cursor = page.next_cursor;
    }
    assert_eq!(actual, expected);
    Ok(())
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario compares public task and space reads"
)]
async fn assert_task_space_reads(fixture: &helpers::Fixture, task: &CreatedTask) {
    let space = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    for read in [
        read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
            .await
            .unwrap(),
        read_task_by_id(&fixture.state, &fixture.person, task.task_id.expose(), None)
            .await
            .unwrap(),
    ] {
        assert_eq!(
            (&read.space.id, &read.space.slug, &read.space.name),
            (&space.id, &space.slug, &space.name)
        );
        assert_eq!(read.task.task_id.expose(), task.task_id.expose());
    }
}

#[tokio::test]
#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no LOCK TABLE statement; the table lock synchronizes concurrent public writes"
)]
async fn change_task_returns_coherent_space_when_renamed_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let before = read_space(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap();
        let task = fixture.task("Concurrent report").await;
        let renaming = fixture.database.begin().await.unwrap();
        renaming
            .execute_unprepared("LOCK TABLE space_slug IN ACCESS EXCLUSIVE MODE")
            .await
            .unwrap();
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let state = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let caller = fixture.agent.clone();
        let changing = task.clone();
        let update = tokio::spawn(async move {
            state
                .run_write(async |write| {
                    finish_task(write, &caller, target(&changing), ended()).await
                })
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        let changes = SpaceChanges::new(
            Some("Renamed team".to_owned()),
            None,
            Some("renamed".to_owned()),
            None,
            None,
        )
        .unwrap();
        let renamed = fixture
            .state
            .run_write_in_transaction(&renaming, async |write| {
                change_space(write, &fixture.person, SPACE, changes).await
            })
            .await
            .unwrap();
        fixture
            .state
            .finish_write(renaming, &renamed.records, renamed.rate_limit_reservation)
            .await
            .unwrap();
        let updated = update.await.unwrap().unwrap();
        assert_eq!(updated.read.task.state, TaskState::Done);
        assert_coherent_space(&updated.read.space, &before, &renamed.value);
        let read = fixture.read(&task).await;
        assert_eq!(read.task.state, TaskState::Done);
        assert_eq!(
            (read.space.name, read.space.slug),
            (renamed.value.name, renamed.value.slug)
        );
    })
    .await;
}

fn assert_coherent_space(actual: &SpaceIdentity, before: &Space, after: &Space) {
    assert_eq!(actual.id, before.id);
    let identities = [
        (before.name.as_str(), before.slug.as_str()),
        (after.name.as_str(), after.slug.as_str()),
    ];
    assert!(
        identities.contains(&(actual.name.as_str(), actual.slug.as_str())),
        "{actual:?}"
    );
}

#[tokio::test]
async fn start_agent_file_store_fails_when_task_is_deleted_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Delete before registration").await;
        let held = Pause::default();
        let deleter = fixture.state_with(Gates {
            personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let deleting = task.clone();
        let deletion = tokio::spawn(async move {
            deleter
                .run_write(async |write| delete_task(write, &person, target(&deleting)).await)
                .await
        });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let registrar = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let agent = fixture.agent.clone();
        let registering = task.clone();
        let streams = fixture.streams.clone();
        let registration = tokio::spawn(async move {
            registrar
                .run_write(async |write| {
                    start_agent_file_store(
                        write,
                        &streams,
                        &agent,
                        target(&registering),
                        NewAgentFileStore {
                            file: agent_file_input(),
                            size: 6,
                        },
                    )
                    .await
                })
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        deletion.await.unwrap().unwrap();
        assert_eq!(
            registration.await.unwrap().unwrap_err().code(),
            "task.not_found"
        );
        assert_eq!(
            read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
                .await
                .unwrap_err()
                .code(),
            "task.not_found"
        );
    })
    .await;
}

#[tokio::test]
async fn report_agent_file_fails_when_agent_file_is_deleted_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("Delete before repeat completion").await;
        let item = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
        put(fixture, &item, b"result").await;
        let pending = Pause::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(pending.gate()),
            ..Gates::default()
        });
        let completion = spawn_completion(first, &fixture.streams, &fixture.agent, &task, &item.id);
        pending.reached().await;
        let error = remove_file_version(&fixture.state, &fixture.person, target(&task), &item.key)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "agent_file.not_found");
        pending.release();
        assert_eq!(completion.await.unwrap().unwrap().agent_file.key, item.key);
        let held = Pause::default();
        let deleter = fixture.state_with(Gates {
            personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let deleting = task.clone();
        let key = item.key.clone();
        let deletion = tokio::spawn(async move {
            remove_file_version(&deleter, &person, target(&deleting), &key).await
        });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let completer = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let completion =
            spawn_completion(completer, &fixture.streams, &fixture.agent, &task, &item.id);
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        deletion.await.unwrap().unwrap();
        assert_eq!(
            completion.await.unwrap().unwrap_err().code(),
            "file.version_deleted"
        );
        assert!(fixture.read(&task).await.files.is_empty());
        assert_finish_serializes_with_concurrent_file_deletion(fixture, &task).await;
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario verifies valid Done input and completed test upload"
)]
fn finish_done_input(headline: &str) -> TaskFinishInput {
    TaskFinishInput::builder()
        .result(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some(headline.to_owned()))
                    .build(),
            )
            .unwrap(),
        )
        .ending(TaskEnding::Done)
        .build()
}

async fn assert_finish_serializes_with_concurrent_file_deletion(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
) {
    assert_finish_waits_for_concurrent_file_deletion(fixture, task).await;
    assert_file_deletion_waits_for_concurrent_finish(fixture).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario verifies finish_task waits on delete_file_version lock in space_agent_file"
)]
async fn assert_finish_waits_for_concurrent_file_deletion(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
) {
    let second = register(&fixture.state, &fixture.streams, &fixture.agent, task).await;
    put(fixture, &second, b"result").await;
    complete_agent_file(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(task),
        &second.id,
    )
    .await
    .unwrap();
    let held = Pause::default();
    let deleter = fixture.state_with(Gates {
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let (person, deleting, key) = (fixture.person.clone(), task.clone(), second.key.clone());
    let deletion = tokio::spawn(async move {
        remove_file_version(&deleter, &person, target(&deleting), &key).await
    });
    held.reached().await;
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let finisher = fixture.state_with(Gates {
        report_pid: Some(report_pid),
        ..Gates::default()
    });
    let (agent, finishing_task, finish_input) = (
        fixture.agent.clone(),
        task.clone(),
        finish_done_input("Finished alongside deletion"),
    );
    let finishing = tokio::spawn(async move {
        finisher
            .run_write(async |write| {
                finish_task(write, &agent, target(&finishing_task), finish_input).await
            })
            .await
    });
    wait_for_space_agent_file_lock(fixture, next_pid(&mut pid).await).await;
    held.release();
    deletion.await.unwrap().unwrap();
    let finished = finishing.await.unwrap().unwrap();
    assert!(finished.read.task.result.unwrap().deliverables.is_empty());
    assert!(fixture.read(task).await.files.is_empty());
}

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario verifies delete_file_version waits on finish_task lock in space_agent_file"
)]
async fn assert_file_deletion_waits_for_concurrent_finish(fixture: &helpers::Fixture) {
    let task = fixture.task("Finish pauses before delete").await;
    let item = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
    put(fixture, &item, b"result").await;
    complete_agent_file(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(&task),
        &item.id,
    )
    .await
    .unwrap();
    let held = Pause::default();
    let finisher = fixture.state_with(Gates {
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let (agent, finishing_task, finish_input) = (
        fixture.agent.clone(),
        task.clone(),
        finish_done_input("Finished before deletion"),
    );
    let finishing = tokio::spawn(async move {
        finisher
            .run_write(async |write| {
                finish_task(write, &agent, target(&finishing_task), finish_input).await
            })
            .await
    });
    held.reached().await;
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let deleter = fixture.state_with(Gates {
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        report_pid: Some(report_pid),
        ..Gates::default()
    });
    let (person, deleting, key) = (fixture.person.clone(), task.clone(), item.key.clone());
    let deletion = tokio::spawn(async move {
        remove_file_version(&deleter, &person, target(&deleting), &key).await
    });
    wait_for_space_agent_file_lock(fixture, next_pid(&mut pid).await).await;
    held.release();
    let finished = finishing.await.unwrap().unwrap();
    assert_eq!(finished.read.task.result.unwrap().deliverables.len(), 1);
    deletion.await.unwrap().unwrap();
    let read = fixture.read(&task).await;
    assert!(read.files.is_empty());
    let deliverables = read.task.result.unwrap().deliverables;
    assert_eq!(deliverables.len(), 1);
    assert!(matches!(
        deliverables[0],
        ResultDeliverable::Tombstone(ref tombstone)
            if tombstone.key == item.key
                && tombstone.name == "report.bin"
                && tombstone.role == TombstoneDeliverableRole::Requested
    ));
}

#[expect(
    clippy::unwrap_used,
    reason = "integration scenario asserts database lock waiter targets space_agent_file"
)]
async fn wait_for_space_agent_file_lock(fixture: &helpers::Fixture, pid: i32) {
    fixture.wait_for_lock(pid).await;
    helpers::wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
        queries.iter().any(|query| {
            query.contains("\"space_agent_file\"")
                && !query.contains("space_task_result_deliverable")
        })
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn report_agent_file_records_caller_once_when_reports_race() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let task = fixture.task("One completion record").await;
        let item = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
        put(fixture, &item, b"result").await;
        let records = Records::default();
        let held = Pause::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let report = spawn_completion(first, &fixture.streams, &fixture.agent, &task, &item.id);
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let duplicate = spawn_completion(second, &fixture.streams, &fixture.agent, &task, &item.id);
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        let first = report.await.unwrap().unwrap();
        let second = duplicate.await.unwrap().unwrap();
        assert_eq!(
            serde_json::to_value(first).unwrap(),
            serde_json::to_value(second).unwrap()
        );
        let records = records.lock().unwrap().clone();
        assert_eq!(records.len(), 2);
        assert_eq!(records.iter().filter(|record| record.is_empty()).count(), 1);
        let record = records.iter().flatten().next().unwrap();
        assert_eq!(record.operation, WriteOperation::CompleteAgentFile);
        assert_eq!(record.refs[0].version, Some(1));
        assert_eq!(record.metadata["version"], 1);
        assert_eq!(record.metadata["size"], 6);
        let caller = record.caller.as_ref().unwrap();
        assert_eq!(caller.person_id, fixture.agent.person_id);
        assert_eq!(caller.agent, fixture.agent.agent);
        assert_eq!(caller.tenant_id, fixture.agent.tenant_id);
        let transaction = fixture.database.begin().await.unwrap();
        let space = resolve_space(&transaction, &fixture.person, SPACE)
            .await
            .unwrap();
        transaction.commit().await.unwrap();
        assert_eq!(record.space_id.as_deref(), Some(space.id.as_str()));
        assert_eq!(fixture.read(&task).await.files.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn change_task_preserves_fields_on_noop_and_records_real_versions() {
    with_postgres(async |fixture| task_report_records(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario assertions verify persisted task reports"
)]
async fn task_report_records(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("Report").await;
    let records = Records::default();
    let state = fixture.recording_state(&records);
    let mut before = serde_json::to_value(fixture.read(&task).await.task).unwrap();
    assert!(before["result"].is_null());
    assert_eq!(before["result_version"], 0);
    let invalid = TaskChanges {
        title: None,
        state: Some(TaskState::Done),
        result: None,
        goal: None,
    };
    let error = state
        .run_write(async |write| change_task(write, &fixture.agent, target(&task), invalid).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    assert!(matches!(
        error,
        TaskError::Validation { field: "state", .. }
    ));
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        before
    );
    assert!(records.lock().unwrap().is_empty());
    report_task(&state, &fixture.agent, &task, report_changes(None)).await;
    before["claim"] = serde_json::to_value(fixture.read(&task).await.task.claim).unwrap();
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        before
    );
    let draft_headline = assert_draft_reports(&state, fixture, &task, &records).await;
    let mut after_result = serde_json::to_value(fixture.read(&task).await.task).unwrap();
    report_task(&state, &fixture.agent, &task, report_changes(None)).await;
    after_result["claim"] = serde_json::to_value(fixture.read(&task).await.task.claim).unwrap();
    assert_eq!(
        serde_json::to_value(fixture.read(&task).await.task).unwrap(),
        after_result
    );
    let child = attach_uploaded_file_and_child(fixture, &task).await;
    let disposable = plan_outline_child(fixture, &task).await;
    assert_planned_title_refused(&state, fixture, &child).await;
    let before_finish = saved_outline(fixture, &fixture.state, &task, None)
        .await
        .unwrap();
    assert_done_finish_and_post_end(&state, fixture, &task, &draft_headline, &records).await;
    assert_partial_results_on_failed_and_canceled(&state, fixture).await;
    assert_outline_deletion_resets(fixture, &task, &disposable, &before_finish.revision).await;
    assert_outline_detaches_child(fixture, &task, &child).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario prepares the child for deletion without changing the surviving child"
)]
async fn plan_outline_child(fixture: &helpers::Fixture, task: &CreatedTask) -> CreatedTask {
    fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                helpers::title("Temporary child"),
            )
            .await
        })
        .await
        .unwrap()
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies the former child stays readable after the parent is deleted"
)]
async fn assert_outline_detaches_child(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
    child: &CreatedTask,
) {
    let state = &fixture.state;
    let before_parent_deletion = saved_outline(fixture, state, child, None).await.unwrap();
    fixture
        .state_with(Gates::default())
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    let deleted = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap_err();
    assert!(matches!(deleted, TaskError::NotFound));
    let surviving_child = read_task(&fixture.state, &fixture.person, SPACE, &child.key, None)
        .await
        .unwrap();
    assert!(surviving_child.task.parent.is_none());
    assert_outline_deletion_reset(fixture, child, before_parent_deletion.revision).await;
    let outline = saved_outline(fixture, state, child, None).await.unwrap();
    assert!(outline.header.unwrap().summary.parent.is_none());
}

async fn saved_outline(
    fixture: &helpers::Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    since: Option<&str>,
) -> Result<TaskOutline, TaskError> {
    read_task_outline(
        state,
        &fixture.person,
        SPACE,
        &task.key,
        TaskOutlineInput::builder()
            .since(since.map(|value| lorebay_core::PageArgument::Text(value.to_owned())))
            .build(),
    )
    .await
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads outlines before and after each ordinary deletion"
)]
async fn assert_outline_deletion_resets(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
    child: &CreatedTask,
    before_finish: &str,
) {
    let state = &fixture.state;
    wait_for_outline("the published result before deletion", async || {
        let page = saved_outline(fixture, state, task, Some(before_finish))
            .await
            .unwrap();
        page.objects
            .iter()
            .any(|row| matches!(row.content, TaskOutlineContent::Result(_)))
            .then_some(())
    })
    .await;
    let writer = fixture.state_with(Gates {
        personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
        ..Gates::default()
    });
    let before = saved_outline(fixture, state, task, None).await.unwrap();
    let file = &before.header.as_ref().unwrap().files[0].file;
    remove_file_version(&writer, &fixture.person, target(task), &file.key)
        .await
        .unwrap();
    assert_outline_deletion_reset(fixture, task, before.revision).await;
    let fresh = saved_outline(fixture, state, task, None).await.unwrap();
    let header = fresh.header.unwrap();
    assert!(header.files.iter().all(|row| row.file.id != file.id));
    writer
        .run_write(async |write| delete_task(write, &fixture.person, target(child)).await)
        .await
        .unwrap();
    assert_outline_deletion_reset(fixture, task, fresh.revision).await;
    let fresh = saved_outline(fixture, state, task, None).await.unwrap();
    let child_id = child.task_id.expose();
    assert!(fresh.objects.iter().all(|row| &row.id != child_id));
}

async fn assert_outline_deletion_reset(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
    revision: String,
) {
    let error = wait_for_outline("the outline reset", async || {
        saved_outline(fixture, &fixture.state, task, Some(&revision))
            .await
            .err()
    })
    .await;
    assert!(
        matches!(error, TaskError::Validation { field: "since", detail, .. } if detail == "Read the outline again.")
    );
}

#[expect(
    clippy::panic,
    reason = "the scenario reports the missing outline change on timeout"
)]
async fn wait_for_outline<T>(expected: &str, read: impl AsyncFn() -> Option<T>) -> T {
    timeout(events::WAIT, async {
        loop {
            if let Some(value) = read().await {
                return value;
            }
            yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("Timed out waiting for {expected} in the committed outline"))
}

#[tokio::test]
async fn read_task_outline_resets_unusable_revisions() {
    helpers::with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Bounded outline").await;
        let state = &fixture.state;
        let base = saved_outline(fixture, state, &task, None).await.unwrap();
        erase_unrelated_account(fixture).await;
        let unchanged = saved_outline(fixture, state, &task, Some(&base.revision))
            .await
            .unwrap();
        assert!(unchanged.header.is_none() && unchanged.objects.is_empty());
        let mut events = append_unrelated_outline_events(fixture, 500).await;
        let delta = saved_outline(fixture, state, &task, Some(&base.revision))
            .await
            .unwrap();
        assert!(delta.header.is_none() && delta.chapters.is_empty() && delta.objects.is_empty());
        let suffix = append_unrelated_outline_events(fixture, 1)
            .await
            .pop()
            .unwrap();
        assert_outline_deletion_reset(fixture, &task, base.revision).await;
        let newest = saved_outline(fixture, state, &task, None).await.unwrap();
        prune_outline_event(fixture, suffix).await;
        assert_outline_deletion_reset(fixture, &task, newest.revision).await;
        append_unrelated_outline_events(fixture, 1).await;
        prune_outline_event(fixture, events.pop().unwrap()).await;
        assert_outline_deletion_reset(fixture, &task, delta.revision).await;
        assert_outline_revision_expires(fixture, &task).await;
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario records an unscoped account erasure through Storage"
)]
async fn erase_unrelated_account(fixture: &helpers::Fixture) {
    use lorebay_storage::{
        Erasure, ErasureCause, ErasureParts, PurgeClass, Scope, ScopeKind, erase,
    };
    use uuid::Uuid;

    let tx = fixture.database.begin().await.unwrap();
    erase(
        &tx,
        &fixture.registry,
        &[Erasure {
            scope: Scope {
                kind: ScopeKind::Account,
                id: Uuid::now_v7(),
            },
            tenant_id: None,
            space_id: None,
            cause: ErasureCause::Erasure,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[expect(
    clippy::unwrap_used,
    reason = "fixture appends unrelated committed events to reach the exact budget"
)]
async fn append_unrelated_outline_events(
    fixture: &helpers::Fixture,
    count: usize,
) -> Vec<uuid::Uuid> {
    let events = (0..count)
        .map(|_| event("test.changed", Utc::now()))
        .collect::<Vec<_>>();
    let tx = fixture.database.begin().await.unwrap();
    fixture.state.events().append(&tx, &events).await.unwrap();
    tx.commit().await.unwrap();
    events.into_iter().map(|event| event.id).collect()
}

#[expect(
    clippy::unwrap_used,
    reason = "fixture removes the exact retained row to model pruning or restoration"
)]
async fn prune_outline_event(fixture: &helpers::Fixture, event: uuid::Uuid) {
    use sea_orm::sea_query::ExprTrait;
    fixture
        .database
        .execute(
            Query::delete()
                .from_table(Alias::new("event"))
                .and_where(Expr::col(Alias::new("id")).eq(event)),
        )
        .await
        .unwrap();
}

#[expect(
    clippy::unwrap_used,
    reason = "fixture resumes the same revision under a changed clock and policy"
)]
async fn assert_outline_revision_expires(fixture: &helpers::Fixture, task: &CreatedTask) {
    use agent_file_stores::support::FixedClock;
    let key = lorebay_types::HashKey::random().unwrap();
    let start = SystemTime::now();
    let day = Duration::from_secs(86_400);
    let state = |now| {
        fixture.state_with(Gates {
            clock: Some(Arc::new(FixedClock(now))),
            hash_key: Some(key.clone()),
            changes_kept: Some(30 * day),
            ..Gates::default()
        })
    };
    let issued = saved_outline(fixture, &state(start), task, None)
        .await
        .unwrap();
    let restricted = fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(start))),
        hash_key: Some(key.clone()),
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_file",
            space_id: None,
        })),
        ..Gates::default()
    });
    saved_outline(
        fixture,
        &state(start + 29 * day),
        task,
        Some(&issued.revision),
    )
    .await
    .unwrap();
    for changed in [restricted, state(start + 30 * day)] {
        let error = saved_outline(fixture, &changed, task, Some(&issued.revision))
            .await
            .unwrap_err();
        assert!(matches!(
            error,
            TaskError::Validation { field: "since", .. }
        ));
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies Planned tasks refuse title edits"
)]
async fn assert_planned_title_refused(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    child: &CreatedTask,
) {
    let planned_edit = state
        .run_write(async |write| {
            change_task(
                write,
                &fixture.agent,
                target(child),
                TaskChanges {
                    title: Some(helpers::title("Renamed planned")),
                    state: None,
                    result: None,
                    goal: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(planned_edit.code(), "task.state_invalid");
    assert_eq!(fixture.read(child).await.task.title, "Planned child");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario attaches completed upload and planned child before delete_task"
)]
async fn attach_uploaded_file_and_child(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
) -> CreatedTask {
    let uploaded = register(&fixture.state, &fixture.streams, &fixture.agent, task).await;
    put(fixture, &uploaded, b"result").await;
    complete_agent_file(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(task),
        &uploaded.id,
    )
    .await
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                helpers::title("Planned child"),
            )
            .await
        })
        .await
        .unwrap()
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "scenario verifies drafts, checkpoint provenance carry-forward, section limits, and headline-only Done refusal"
)]
async fn assert_draft_reports(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    task: &CreatedTask,
    records: &Records,
) -> String {
    let cp1 = append(&fixture.state, &fixture.agent, task, "Checkpoint 1").await;
    let first_draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Draft 1".to_owned()))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Use normalized tables")
                    .reason(Some("Queryable FKs".to_owned()))
                    .alternatives_ruled_out(Some("JSONB".to_owned()))
                    .dead_ends(Some("Single blob".to_owned()))
                    .build(),
            ])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("V-1 initial check")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .evidence(Some("cargo check".to_owned()))
                    .build(),
            ])
            .open(vec![
                OpenNoteInput::builder()
                    .kind(OpenNoteKind::Note)
                    .text("Reviewer note 1")
                    .build(),
                OpenNoteInput::builder()
                    .kind(OpenNoteKind::WatchFor)
                    .text("Watch SQLite limits")
                    .if_happens(Some("Keep batch 500".to_owned()))
                    .build(),
            ])
            .next(Some("Start in task_results.rs".to_owned()))
            .confidence(Some(
                ResultConfidence::builder()
                    .level(ConfidenceLevel::High)
                    .reason("All sections exercised")
                    .build(),
            ))
            .build(),
    )
    .unwrap();
    report_task(
        state,
        &fixture.agent,
        task,
        report_changes(Some(first_draft)),
    )
    .await;
    let clock = Arc::new(agent_file_stores::support::FixedClock(SystemTime::now()));
    let clocked = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let cp2 = append(&clocked, &fixture.agent, task, "Checkpoint 2").await;
    let recorded = fixture.state_with(Gates {
        records: Some(records.clone()),
        clock: Some(clock),
        ..Gates::default()
    });
    let second_draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Draft 2".to_owned()))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Use normalized tables")
                    .reason(Some("Queryable FKs".to_owned()))
                    .alternatives_ruled_out(Some("JSONB".to_owned()))
                    .dead_ends(Some("Single blob".to_owned()))
                    .build(),
            ])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("V-1 initial check")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .evidence(Some("cargo check".to_owned()))
                    .build(),
                VerifiedItemInput::builder()
                    .what("V-2 added after CP-2")
                    .outcome(VerifiedAgentOutcome::NotRun)
                    .build(),
            ])
            .open(vec![
                OpenNoteInput::builder()
                    .kind(OpenNoteKind::Note)
                    .text("Reviewer note 1")
                    .build(),
            ])
            .next(Some("Start in task_results.rs".to_owned()))
            .confidence(Some(
                ResultConfidence::builder()
                    .level(ConfidenceLevel::High)
                    .reason("All sections exercised")
                    .build(),
            ))
            .build(),
    )
    .unwrap();
    report_task(
        &recorded,
        &fixture.agent,
        task,
        report_changes(Some(second_draft)),
    )
    .await;
    assert_draft_provenance_and_deliverables(fixture, task, &cp1, &cp2).await;
    let outline = outline_with_files_refused(fixture, task).await;
    let draft = outline.header.unwrap().draft.unwrap();
    assert!(draft.deliverables.is_empty());
    assert_eq!(draft.empty_sections, [ResultSection::Deliverables]);
    assert_draft_refusals(state, fixture, task).await;
    "Draft 2".to_owned()
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies checkpoint carry-forward and deliverable Files API order"
)]
async fn assert_draft_provenance_and_deliverables(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
    cp1: &lorebay_core::CheckpointAdded,
    cp2: &lorebay_core::CheckpointAdded,
) {
    let linked = fixture
        .state
        .run_write(async |write| {
            lorebay_core::link_agent_file(
                write,
                &fixture.agent,
                target(task),
                lorebay_core::NewAgentFileLink::builder()
                    .address(
                        lorebay_core::LinkAddress::try_from("https://example.com/spec".to_owned())
                            .unwrap(),
                    )
                    .title(Some(
                        lorebay_core::LinkText::try_from("Spec".to_owned()).unwrap(),
                    ))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(linked.file.key, "F-1");
    let read = fixture.read(task).await;
    assert_eq!(read.task.result_version, 0);
    let result = read.task.result.as_ref().unwrap();
    assert_eq!(result.headline.as_deref(), Some("Draft 2"));
    assert_eq!(result.deliverables.len(), 1);
    assert!(matches!(
        &result.deliverables[0],
        ResultDeliverable::File(file) if file.file.key == "F-1"
    ));
    assert_eq!(
        result.decisions[0].checkpoint.as_deref(),
        Some(cp1.checkpoint.id.as_str())
    );
    assert_eq!(
        result.verified[0].checkpoint.as_deref(),
        Some(cp1.checkpoint.id.as_str())
    );
    assert_eq!(
        result.verified[1].checkpoint.as_deref(),
        Some(cp2.checkpoint.id.as_str())
    );
    assert_eq!(
        result.open[0].checkpoint.as_deref(),
        Some(cp1.checkpoint.id.as_str())
    );
    assert_eq!(result.verified_count.as_deref(), Some("0 of 2 checked"));
    assert!(result.empty_sections.is_empty());
    assert!(
        read_task_results(&fixture.state, &fixture.person, SPACE, &task.key, page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "scenario verifies 20,000-char section cap and Done-without-headline refusal"
)]
async fn assert_draft_refusals(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    task: &CreatedTask,
) {
    let over_cap = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Over cap".to_owned()))
            .decisions(vec![
                DecisionInput::builder().choice("a".repeat(20_001)).build(),
            ])
            .build(),
    )
    .unwrap();
    let cap_err = state
        .run_write(async |write| {
            change_task(
                write,
                &fixture.agent,
                target(task),
                report_changes(Some(over_cap)),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(cap_err.code(), "validation.failed");
    assert!(matches!(
        cap_err,
        TaskError::ResultSectionTooLong {
            section: ResultSection::Decisions,
            actual: 20_001,
            limit: 20_000,
            ..
        }
    ));
    let no_headline = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .next(Some("No headline".to_owned()))
                    .build(),
            )
            .unwrap(),
        ),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    let error = state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(task), no_headline).await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    assert!(matches!(
        error,
        TaskError::Validation {
            field: "result.headline",
            code: "required",
            ..
        }
    ));
    let after_refusal = fixture.read(task).await;
    assert_eq!(
        after_refusal
            .task
            .result
            .as_ref()
            .unwrap()
            .headline
            .as_deref(),
        Some("Draft 2")
    );
    assert_eq!(after_refusal.task.result_version, 0);
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "scenario verifies finish_task snapshot, bare repeat and post-end guards"
)]
async fn assert_done_finish_and_post_end(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    task: &CreatedTask,
    draft_headline: &str,
    records: &Records,
) {
    let bare_done = TaskFinishInput {
        spend: None,
        title: None,
        result: None,
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(task), bare_done.clone()).await
        })
        .await
        .unwrap();
    let versions = read_task_results(state, &fixture.person, SPACE, &task.key, page())
        .await
        .unwrap()
        .items;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].version, 1);
    assert_eq!(versions[0].result.headline.as_deref(), Some(draft_headline));
    assert_eq!(versions[0].result.deliverables.len(), 2);
    assert_eq!(versions[0].result.decisions.len(), 1);
    assert_eq!(versions[0].result.verified.len(), 2);
    assert_eq!(versions[0].result.open.len(), 1);
    assert_eq!(
        versions[0].result.next.as_deref(),
        Some("Start in task_results.rs")
    );
    assert_eq!(
        versions[0].result.confidence.as_ref().map(|c| c.level),
        Some(ConfidenceLevel::High)
    );
    assert!(versions[0].result.empty_sections.is_empty());
    assert_tied_result_sections(fixture, task).await;
    state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), bare_done).await)
        .await
        .unwrap();
    assert_eq!(
        read_task_results(state, &fixture.person, SPACE, &task.key, page())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    let done_with_result = state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), ended()).await)
        .await
        .unwrap_err();
    assert_eq!(done_with_result.code(), "task.state_invalid");
    let later_draft = state
        .run_write(async |write| {
            change_task(
                write,
                &fixture.agent,
                target(task),
                report_changes(Some(
                    TaskResultInput::try_new(
                        TaskResultDraft::builder()
                            .headline(Some("After done".to_owned()))
                            .build(),
                    )
                    .unwrap(),
                )),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(later_draft.code(), "task.state_invalid");
    assert_planned_finish_refused(state, fixture, task).await;
    assert_report_records(records);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts persisted outline records"
)]
async fn assert_tied_result_sections(fixture: &helpers::Fixture, task: &CreatedTask) {
    let outline = read_task_outline(
        &fixture.state,
        &fixture.person,
        SPACE,
        &task.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    let result = outline
        .objects
        .iter()
        .find_map(|row| match &row.content {
            TaskOutlineContent::Result(version) => Some(&version.result),
            _ => None,
        })
        .unwrap();
    assert!(result.empty_sections.is_empty());
    let checkpoint_time = outline.chapters[2].at;
    let sections = outline
        .objects
        .iter()
        .filter(|row| {
            matches!(
                row.content,
                TaskOutlineContent::Decision(..)
                    | TaskOutlineContent::OpenNote(..)
                    | TaskOutlineContent::Verification(..)
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(sections.len(), 4);
    assert!(
        sections
            .iter()
            .all(|row| row.chapter == 2 && row.at == checkpoint_time)
    );

    let hidden = outline_with_files_refused(fixture, task).await;
    assert!(hidden.header.unwrap().files.is_empty());
    assert!(hidden.objects.iter().all(|row| match &row.content {
        TaskOutlineContent::Result(version) => {
            version.result.deliverables.is_empty()
                && version.result.empty_sections == [ResultSection::Deliverables]
        }
        TaskOutlineContent::File(_) | TaskOutlineContent::LinkStatus(_) => false,
        _ => true,
    }));
    assert!(hidden.objects.iter().any(|row| matches!(
        &row.content, TaskOutlineContent::Verification(_, item)
            if item.evidence.as_deref() == Some("cargo check")
    )));
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reads the task under the file policy"
)]
async fn outline_with_files_refused(
    fixture: &helpers::Fixture,
    task: &CreatedTask,
) -> lorebay_core::TaskOutline {
    let refused = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_file",
            space_id: None,
        })),
        ..Gates::default()
    });
    read_task_outline(
        &refused,
        &fixture.person,
        SPACE,
        &task.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap()
}

#[expect(
    clippy::too_many_lines,
    clippy::unwrap_used,
    reason = "scenario verifies Failed/Canceled preserve partial draft read-only and empty_sections"
)]
async fn assert_partial_results_on_failed_and_canceled(
    state: &LibraryState,
    fixture: &helpers::Fixture,
) {
    let headline_only = new_task(state, &fixture.agent, "Headline only Done").await;
    state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(&headline_only), ended()).await
        })
        .await
        .unwrap();
    let read_hl = fixture.read(&headline_only).await;
    assert_eq!(
        read_hl.task.result.as_ref().unwrap().empty_sections,
        vec![
            ResultSection::Deliverables,
            ResultSection::Decisions,
            ResultSection::Verified,
            ResultSection::Open,
            ResultSection::Next,
            ResultSection::Confidence,
        ]
    );

    let failed_task = new_task(state, &fixture.agent, "Failed partial").await;
    let partial = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .next(Some("Resume step".to_owned()))
            .build(),
    )
    .unwrap();
    report_task(
        state,
        &fixture.agent,
        &failed_task,
        report_changes(Some(partial)),
    )
    .await;
    state
        .run_write(async |write| {
            finish_task(
                write,
                &fixture.agent,
                target(&failed_task),
                TaskFinishInput {
                    spend: None,
                    title: None,
                    result: None,
                    review: None,
                    reviewer: None,
                    ending: TaskEnding::Failed(
                        lorebay_core::TaskFailureInput::builder()
                            .reason(
                                lorebay_core::TaskReason::try_from("Blocked".to_owned()).unwrap(),
                            )
                            .build(),
                    ),
                },
            )
            .await
        })
        .await
        .unwrap();
    let read_failed = fixture.read(&failed_task).await;
    assert_eq!(read_failed.task.result_version, 0);
    assert_eq!(
        read_failed.task.result.as_ref().unwrap().next.as_deref(),
        Some("Resume step")
    );
    assert!(
        read_task_results(state, &fixture.person, SPACE, &failed_task.key, page())
            .await
            .unwrap()
            .items
            .is_empty()
    );

    let canceled_task = new_task(state, &fixture.agent, "Canceled partial").await;
    let partial_cancel = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .open(vec![
                OpenNoteInput::builder()
                    .kind(OpenNoteKind::Note)
                    .text("Partial open note")
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    report_task(
        state,
        &fixture.agent,
        &canceled_task,
        report_changes(Some(partial_cancel)),
    )
    .await;
    state
        .run_write(async |write| {
            cancel_task(
                write,
                &fixture.agent,
                target(&canceled_task),
                lorebay_core::CancelTaskInput::builder()
                    .reason(lorebay_core::TaskCancelReason::Agent {
                        code: lorebay_core::TaskCancelCode::Stopped,
                        words: lorebay_core::TaskReason::try_from("No longer needed".to_owned())
                            .unwrap(),
                        of: None,
                    })
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let read_canceled = fixture.read(&canceled_task).await;
    assert_eq!(read_canceled.task.result_version, 0);
    assert_eq!(
        read_canceled.task.result.as_ref().unwrap().open[0].text,
        "Partial open note"
    );
    assert!(
        read_task_results(state, &fixture.person, SPACE, &canceled_task.key, page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies planned task finish refusal and result version stability"
)]
async fn assert_planned_finish_refused(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    task: &CreatedTask,
) {
    let root = new_task(&fixture.state, &fixture.agent, "Root").await;
    let planned = fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                &fixture.agent,
                SPACE,
                root.task_id.expose(),
                helpers::title("Planned"),
            )
            .await
        })
        .await
        .unwrap();
    let planned_done = state
        .run_write(async |write| {
            finish_task(
                write,
                &fixture.agent,
                target(&planned),
                TaskFinishInput {
                    spend: None,
                    title: None,
                    result: None,
                    review: None,
                    reviewer: None,
                    ending: TaskEnding::Done,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(planned_done.code(), "task.state_invalid");
    assert_eq!(
        read_task_results(state, &fixture.person, SPACE, &task.key, page())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts recorded task write operations and event versions"
)]
fn assert_report_records(records: &Records) {
    let committed = records.lock().unwrap();
    assert_eq!(committed.len(), 6);
    assert_eq!(committed[1][0].refs[0].version, None);
    assert_eq!(committed[2][0].refs[0].version, None);
    assert!(
        [0, 3, 5]
            .into_iter()
            .all(|index| committed[index].is_empty())
    );
    assert_eq!(committed[4][0].operation, WriteOperation::FinishTask);
    assert_eq!(committed[4][0].event_kind, Some(TASK_FINISHED));
    assert_eq!(committed[4][0].refs[0].version, Some(1));
    let draft_ref = committed[1][0].refs[0].record.as_ref().unwrap();
    let finish_ref = committed[4][0].refs[0].record.as_ref().unwrap();
    assert_eq!(
        (&draft_ref.kind, draft_ref.id),
        (&finish_ref.kind, finish_ref.id)
    );
    assert_eq!(finish_ref.key.as_deref(), Some("T-1"));
}

fn report_changes(result: Option<TaskResultInput>) -> TaskChanges {
    TaskChanges {
        title: None,
        state: Some(TaskState::Working),
        result,
        goal: None,
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario reports task changes through the owned entry"
)]
async fn report_task(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    changes: TaskChanges,
) {
    state
        .run_write(async |write| change_task(write, caller, target(task), changes).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn change_task_preserves_fields_on_noop_and_records_real_versions_sqlite() {
    helpers::with_sqlite(async |fixture, _| task_report_records(fixture).await).await;
}

fn assert_consecutive(keys: impl IntoIterator<Item = String>, prefix: &str) {
    let keys: Vec<_> = keys.into_iter().collect();
    assert_eq!(keys.len(), POSTGRES_CONNECTIONS);
    let expected: BTreeSet<_> = (1..=POSTGRES_CONNECTIONS)
        .map(|number| format!("{prefix}-{number}"))
        .collect();
    assert_eq!(keys.into_iter().collect::<BTreeSet<_>>(), expected);
}

#[expect(clippy::unwrap_used, reason = "valid test result fixture")]
fn ended() -> TaskFinishInput {
    TaskFinishInput {
        spend: None,
        title: None,
        result: Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Done".to_owned()))
                    .build(),
            )
            .unwrap(),
        ),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    }
}

#[tokio::test]
async fn verify_task_records_item_verified_event_postgres() {
    with_postgres(async |fixture| verify_task_event_and_delete(fixture).await).await;
}

#[tokio::test]
async fn verify_task_records_item_verified_event_sqlite() {
    helpers::with_sqlite(async |fixture, _| verify_task_event_and_delete(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies task.item_verified event fields, precedence and explicit delete"
)]
async fn verify_task_event_and_delete(fixture: &helpers::Fixture) {
    fixture.space().await;
    let scout = setup_scout_agent(fixture).await;
    let task = fixture.task("Verified event task").await;
    finish_with_verified_item(fixture, &task).await;
    let failed = fixture
        .state
        .run_write(async |write| {
            verify_task(
                write,
                &scout,
                target(&task),
                "V-1",
                VerifyTaskInput::builder()
                    .pass(false)
                    .evidence(Some("https://ci.example.com/2".to_owned()))
                    .note(Some(
                        TaskNote::try_from("Secret note text".to_owned()).unwrap(),
                    ))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(failed.item.state, VerifiedItemState::Failed);
    let checked = fixture
        .state
        .run_write(async |write| {
            verify_task(
                write,
                &fixture.person,
                target(&task),
                "V-1",
                VerifyTaskInput::builder().pass(true).build(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(checked.item.state, VerifiedItemState::Checked);
    assert_eq!(checked.verified_count, "1 of 1 checked");
    assert_verified_events_and_delete(fixture, &task).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper provisions another party agent"
)]
async fn setup_scout_agent(fixture: &helpers::Fixture) -> Caller {
    let bob_id = uuid::Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &bob_id,
                PersonDetails::new("bob".to_owned(), "Bob".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let bob_person = Caller {
        person_id: bob_id,
        account_id: Some(uuid::Uuid::now_v7().to_string()),
        agent: None,
        ..fixture.person.clone()
    };
    fixture.agent_named(&bob_person, "Scout").await
}

#[expect(clippy::unwrap_used, reason = "scenario helper finishes task with V-1")]
async fn finish_with_verified_item(fixture: &helpers::Fixture, task: &CreatedTask) {
    let finish = TaskFinishInput::builder()
        .result(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Done".to_owned()))
                    .verified(vec![
                        VerifiedItemInput::builder()
                            .what("Unit tests pass")
                            .outcome(VerifiedAgentOutcome::Pass)
                            .evidence(Some("https://ci.example.com/1".to_owned()))
                            .build(),
                    ])
                    .build(),
            )
            .unwrap(),
        )
        .ending(TaskEnding::Done)
        .build();
    let finished = fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), finish).await)
        .await
        .unwrap();
    let item = &finished.read.task.result.as_ref().unwrap().verified[0];
    assert_eq!(item.state, VerifiedItemState::ClaimedPass);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies task.item_verified payload and explicit delete"
)]
async fn assert_verified_events_and_delete(fixture: &helpers::Fixture, task: &CreatedTask) {
    let events: Vec<_> = helpers::wait_for_events(&fixture.database, 2, |event| {
        event.kind == TASK_ITEM_VERIFIED.name
    })
    .await
    .unwrap()
    .into_iter()
    .filter(|event| event.kind == TASK_ITEM_VERIFIED.name)
    .collect();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].refs.version, Some(1));
    assert_eq!(events[0].refs.record.as_ref().unwrap().kind, "task");
    assert_eq!(
        events[0].refs.record.as_ref().unwrap().key.as_deref(),
        Some(task.key.as_str())
    );
    assert!(events[0].recipients.is_empty());
    assert_eq!(
        events[0].states,
        Some(States {
            before: Some("claimed_pass".to_owned()),
            after: Some("failed".to_owned()),
        })
    );
    assert_eq!(events[0].metadata["item"], "V-1");
    assert_eq!(events[0].metadata["pass"], false);
    assert_eq!(events[0].metadata["independent"], true);
    let serialized = serde_json::to_string(&events).unwrap();
    assert!(!serialized.contains("Unit tests pass"));
    assert!(!serialized.contains("Secret note text"));
    assert!(!serialized.contains("ci.example.com"));
    assert_eq!(
        events[1].states,
        Some(States {
            before: Some("failed".to_owned()),
            after: Some("checked".to_owned()),
        })
    );
    assert!(events[1].recipients.is_empty());
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    let deleted = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap_err();
    assert_eq!(deleted.code(), "task.not_found");
}

#[tokio::test]
async fn finish_task_persists_many_short_verified_items_postgres() {
    with_postgres(async |fixture| finish_many_short_verified_items(fixture).await).await;
}

#[tokio::test]
async fn finish_task_persists_many_short_verified_items_sqlite() {
    helpers::with_sqlite(async |fixture, _| finish_many_short_verified_items(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies batch persistence, readback and delete for many short verified items"
)]
async fn finish_many_short_verified_items(fixture: &helpers::Fixture) {
    const COUNT: usize = 10_000;
    fixture.space().await;
    let task = fixture.task("Many verified items").await;
    let items: Vec<_> = (0..COUNT)
        .map(|_| {
            VerifiedItemInput::builder()
                .what("a")
                .outcome(VerifiedAgentOutcome::NotRun)
                .build()
        })
        .collect();
    let finish = TaskFinishInput::builder()
        .result(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Done".to_owned()))
                    .verified(items)
                    .build(),
            )
            .unwrap(),
        )
        .ending(TaskEnding::Done)
        .build();
    let finished = fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), finish).await)
        .await
        .unwrap();
    let result = finished.read.task.result.as_ref().unwrap();
    let verified = &result.verified;
    assert_eq!(verified.len(), COUNT);
    assert_eq!(verified[0].key, "V-1");
    assert_eq!(verified[COUNT - 1].key, "V-10000");
    assert_eq!(result.verified_count.as_deref(), Some("0 of 10000 checked"));
    let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap();
    assert_eq!(read.task.result.as_ref().unwrap().verified.len(), COUNT);
    let results = read_task_results(
        &fixture.state,
        &fixture.person,
        SPACE,
        &task.key,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(results.items[0].result.verified.len(), COUNT);
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(&task)).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn review_task_records_events_rotates_leads_and_holds_past_done_window_postgres() {
    with_postgres(async |fixture| review_task_core_flow(fixture).await).await;
}

#[tokio::test]
async fn review_task_records_events_rotates_leads_and_holds_past_done_window_sqlite() {
    helpers::with_sqlite(async |fixture, _| review_task_core_flow(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts review_task events, lead rotation and >7d to_review retention"
)]
async fn review_task_core_flow(fixture: &helpers::Fixture) {
    fixture.space().await;
    let bob_id = add_space_admin(fixture, "bob", "Bob").await;
    let carol_id = add_space_admin(fixture, "carol", "Carol").await;
    let clock = Arc::new(task_claims::StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let t1 = create_and_finish_review(&state, &fixture.agent, SPACE, "Lead rotate 1", true).await;
    let lead_a = t1
        .read
        .task
        .review_request
        .as_ref()
        .unwrap()
        .expect_full()
        .waits_on
        .as_ref()
        .unwrap()
        .id
        .clone();
    assert!(lead_a == bob_id || lead_a == carol_id);
    let t2 = create_and_finish_review(&state, &fixture.agent, SPACE, "Lead rotate 2", true).await;
    let lead_b = t2
        .read
        .task
        .review_request
        .as_ref()
        .unwrap()
        .expect_full()
        .waits_on
        .as_ref()
        .unwrap()
        .id
        .clone();
    assert_ne!(lead_b, lead_a);
    assert!(lead_b == bob_id || lead_b == carol_id);

    let t3 = finish_and_ask_review_on_delivered(&state, fixture, &bob_id).await;
    assert_solo_no_reviewer(fixture, &state).await;
    assert_ownerless_review_task_no_reviewer(fixture, &state).await;
    assert_review_asked_and_finished_events(fixture, (&t1.read.task.key, &lead_a), &t3.key).await;
    assert_to_review_survives_done_window(&state, fixture, &clock, &t1.read.task.key).await;
    state
        .run_write(async |write| delete_task(write, &fixture.person, target(&t3)).await)
        .await
        .unwrap();
    let deleted = read_task(&state, &fixture.person, SPACE, &t3.key, None)
        .await
        .unwrap_err();
    assert_eq!(deleted.code(), "task.not_found");
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts No reviewer yet when no outside lead exists"
)]
async fn assert_solo_no_reviewer(fixture: &helpers::Fixture, state: &LibraryState) {
    create_space_for_agent(
        state,
        &fixture.agent,
        NewSpace::new("Solo".to_owned(), Some("solo".to_owned())).unwrap(),
        false,
    )
    .await
    .unwrap();
    let solo_done =
        create_and_finish_review(state, &fixture.agent, "solo", "Solo task", true).await;
    assert_eq!(
        solo_done.read.task.review_words.as_deref(),
        Some("No reviewer yet")
    );
    let solo_finished = helpers::wait_for_events(&fixture.database, 1, |event| {
        event.kind == TASK_FINISHED.name
            && event
                .refs
                .record
                .as_ref()
                .and_then(|record| record.key.as_deref())
                == Some(solo_done.read.task.key.as_str())
    })
    .await
    .unwrap();
    assert!(solo_finished.last().unwrap().recipients.is_empty());
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario verifies review_task hitting No reviewer yet in an ownerless space"
)]
async fn assert_ownerless_review_task_no_reviewer(
    fixture: &helpers::Fixture,
    state: &LibraryState,
) {
    let (space_id, dave_id) = setup_ownerless_contributor_space(fixture, state).await;
    let delivered = create_and_finish_review(
        state,
        &fixture.agent,
        "ownerless",
        "Ownerless review",
        false,
    )
    .await;
    state
        .run_write(async |write| remove_person(write, &fixture.person.tenant_id, &dave_id).await)
        .await
        .unwrap();
    let asked = state
        .run_write(async |write| {
            review_task(
                write,
                &fixture.agent,
                lorebay_core::TaskTarget {
                    path_space: Some("ownerless"),
                    task_id: &delivered.read.task.key,
                },
                ReviewTaskInput {
                    reviewer: Some(ReviewerRef::IdOrUsername(fixture.person.person_id.clone())),
                },
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(asked.review, TaskReviewState::Unreviewed);
    assert_eq!(asked.review_words, "No reviewer yet");
    assert!(asked.request.is_none());
    let events = helpers::wait_for_events(&fixture.database, 1, |event| {
        event.kind == TASK_REVIEW_ASKED.name && event.refs.space_id == Some(space_id)
    })
    .await
    .unwrap();
    let review_event = events
        .iter()
        .find(|event| event.kind == TASK_REVIEW_ASKED.name && event.refs.space_id == Some(space_id))
        .unwrap();
    assert_eq!(review_event.metadata["no_reviewer_yet"], true);
    assert!(review_event.recipients.is_empty());
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == REQUEST_CREATED.name && e.refs.space_id == Some(space_id))
            .count(),
        0
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper creates a space where alice is a contributor under another owner"
)]
async fn setup_ownerless_contributor_space(
    fixture: &helpers::Fixture,
    state: &LibraryState,
) -> (uuid::Uuid, String) {
    let dave_id = uuid::Uuid::now_v7().to_string();
    state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &dave_id,
                PersonDetails::new("dave".to_owned(), "Dave".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let dave = Caller {
        person_id: dave_id.clone(),
        account_id: Some(uuid::Uuid::now_v7().to_string()),
        agent: None,
        ..fixture.person.clone()
    };
    let (space, _) = state
        .run_write(async |write| {
            create_space(
                write,
                &dave,
                NewSpace::new("Ownerless".to_owned(), Some("ownerless".to_owned())).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, &dave, "ownerless", "alice", SpaceRole::Contributor)
        .await
        .unwrap();
    fixture.join_agent(&fixture.agent, "ownerless").await;
    (space.id.parse().unwrap(), dave_id)
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper adds an outside space admin"
)]
async fn add_space_admin(fixture: &helpers::Fixture, username: &str, name: &str) -> String {
    let person_id = uuid::Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &person_id,
                PersonDetails::new(username.to_owned(), name.to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        username,
        SpaceRole::Admin,
    )
    .await
    .unwrap();
    person_id
}

#[expect(clippy::unwrap_used, reason = "scenario helper finishes a direct task")]
async fn create_and_finish_review(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    title: &str,
    review: bool,
) -> lorebay_core::TaskWrite {
    let created = state
        .run_write(async |write| create_task(write, caller, space, helpers::title(title)).await)
        .await
        .unwrap();
    let input = TaskFinishInput::builder()
        .result(Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Secret result headline".to_owned()))
                    .build(),
            )
            .unwrap(),
        ))
        .review(review.then_some(true))
        .ending(TaskEnding::Done)
        .build();
    state
        .run_write(async |write| finish_task(write, caller, target(&created), input).await)
        .await
        .unwrap()
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper opens late review via review_task"
)]
async fn finish_and_ask_review_on_delivered(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob_id: &str,
) -> CreatedTask {
    let delivered = state
        .run_write(async |write| {
            create_task(
                write,
                &fixture.agent,
                SPACE,
                helpers::title("Secret review task"),
            )
            .await
        })
        .await
        .unwrap();
    let input = TaskFinishInput::builder()
        .result(Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Secret headline".to_owned()))
                    .build(),
            )
            .unwrap(),
        ))
        .ending(TaskEnding::Done)
        .build();
    state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, target(&delivered), input).await
        })
        .await
        .unwrap();
    let asked = state
        .run_write(async |write| {
            review_task(
                write,
                &fixture.agent,
                target(&delivered),
                ReviewTaskInput {
                    reviewer: Some(ReviewerRef::IdOrUsername(bob_id.to_owned())),
                },
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(asked.review, TaskReviewState::Unreviewed);
    assert!(asked.request.is_some());
    delivered
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts recorded event payloads for task.finished, request.created and task.review_asked"
)]
async fn assert_review_asked_and_finished_events(
    fixture: &helpers::Fixture,
    (t1_key, lead_a): (&str, &str),
    t3_key: &str,
) {
    let events = helpers::wait_for_events(&fixture.database, 7, |event| {
        matches!(
            event.kind.as_str(),
            "task.finished" | "request.created" | "task.review_asked"
        )
    })
    .await
    .unwrap();
    let t1_finished = events
        .iter()
        .find(|e| {
            e.kind == TASK_FINISHED.name
                && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(t1_key)
        })
        .unwrap();
    assert_eq!(
        t1_finished.recipients,
        [uuid::Uuid::parse_str(&fixture.person.person_id).unwrap()]
    );
    let r1_created = events
        .iter()
        .find(|e| {
            e.kind == REQUEST_CREATED.name
                && e.metadata.get("waits_on_after").and_then(|v| v.as_str()) == Some(lead_a)
        })
        .unwrap();
    assert_eq!(r1_created.metadata["kind"], "result");
    assert_eq!(r1_created.metadata["blocking"], false);
    assert_eq!(
        r1_created.recipients,
        [uuid::Uuid::parse_str(lead_a).unwrap()]
    );
    let review_event = events
        .iter()
        .find(|e| e.kind == TASK_REVIEW_ASKED.name)
        .unwrap();
    assert_eq!(review_event.operation, "ReviewTask");
    assert_eq!(review_event.refs.version, Some(1));
    assert_eq!(
        review_event
            .refs
            .record
            .as_ref()
            .and_then(|r| r.key.as_deref()),
        Some(t3_key)
    );
    assert!(review_event.recipients.is_empty());
    assert_eq!(review_event.metadata["no_reviewer_yet"], false);
    let serialized = serde_json::to_string(review_event).unwrap();
    assert!(!serialized.contains("Secret review task"));
    assert!(!serialized.contains("Secret headline"));
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts to_review outlives the 7-day done window"
)]
async fn assert_to_review_survives_done_window(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    clock: &task_claims::StepClock,
    t1_key: &str,
) {
    let delivered_done =
        create_and_finish_review(state, &fixture.agent, SPACE, "Drops from done", false).await;
    clock.advance(8 * 86_400);
    let listed = list_task_groups(
        state,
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
    let to_review = listed
        .groups
        .as_ref()
        .unwrap()
        .iter()
        .find(|group| group.group == TaskGroup::ToReview)
        .unwrap();
    assert!(to_review.count >= 3);
    assert!(
        listed
            .items
            .iter()
            .any(|item| item.key == t1_key && item.group == Some(TaskGroup::ToReview))
    );
    let done = listed
        .items
        .iter()
        .filter(|item| item.group == Some(TaskGroup::Done))
        .count();
    assert_eq!(done, 0);
    let expired = read_task(
        state,
        &fixture.person,
        SPACE,
        &delivered_done.read.task.key,
        None,
    )
    .await
    .unwrap();
    assert_eq!(expired.task.group, None);
    let still_waiting = read_task(state, &fixture.person, SPACE, t1_key, None)
        .await
        .unwrap();
    assert_eq!(still_waiting.task.group, Some(TaskGroup::ToReview));
    assert_eq!(still_waiting.task.review, Some(TaskReviewState::Unreviewed));
}

#[tokio::test]
async fn task_verdicts_record_events_supersede_and_hold_returned_past_done_window_postgres() {
    with_postgres(async |fixture| task_verdicts_core_flow(fixture).await).await;
}

#[tokio::test]
async fn task_verdicts_record_events_supersede_and_hold_returned_past_done_window_sqlite() {
    helpers::with_sqlite(async |fixture, _| task_verdicts_core_flow(fixture).await).await;
}

async fn task_verdicts_core_flow(fixture: &helpers::Fixture) {
    fixture.space().await;
    let bob_id = add_space_admin(fixture, "bob", "Bob").await;
    let bob = Caller {
        person_id: bob_id.clone(),
        account_id: Some(uuid::Uuid::now_v7().to_string()),
        agent: None,
        ..fixture.person.clone()
    };
    let clock = Arc::new(task_claims::StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        ..Gates::default()
    });
    let (t_acc_key, t_dec_key, t_dup_key, t_ret_key) =
        assert_verdict_events_and_resolution(&state, fixture, &bob).await;
    assert_verdict_supersede_and_delete(
        &state,
        fixture,
        &bob,
        (&t_acc_key, &t_dec_key, &t_dup_key),
    )
    .await;
    assert_returned_survives_done_window(&state, fixture, &bob, &clock, &t_ret_key).await;
}

async fn assert_verdict_events_and_resolution(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob: &Caller,
) -> (String, String, String, String) {
    let (acc_key, ret_key, dec_key, dup_key) = record_initial_verdicts(state, fixture, bob).await;
    assert_recorded_verdict_events(fixture, (&acc_key, &ret_key, &dec_key, &dup_key)).await;
    (acc_key, dec_key, dup_key, ret_key)
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper records accept, return and decline on fresh tasks"
)]
async fn record_initial_verdicts(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob: &Caller,
) -> (String, String, String, String) {
    let acc_key = create_and_finish_review(state, &fixture.agent, SPACE, "Accept target", true)
        .await
        .read
        .task
        .key;
    let ret_key = finish_and_ask_review_on_delivered_by_alice(state, fixture, bob)
        .await
        .read
        .task
        .key;
    let dup_key = create_and_finish_review(state, &fixture.agent, SPACE, "Dup target", false)
        .await
        .read
        .task
        .key;
    let dec_key = create_and_finish_review(state, &fixture.agent, SPACE, "Decline target", false)
        .await
        .read
        .task
        .key;
    let ret_reason = TaskReason::try_from("Secret sensitive return note".to_owned()).unwrap();
    let accept_in = AcceptTaskInput::builder().version(1).build();
    let return_in = ReturnTaskInput::builder()
        .version(1)
        .reason(ret_reason)
        .tag(Some(TaskReturnTag::NeedsEvidence))
        .build();
    let decline_in = DeclineTaskInput::builder()
        .version(1)
        .reason(TaskDeclineReason::Duplicate)
        .of(Some(dup_key.clone()))
        .build();
    state
        .run_write(async |w| accept_task(w, bob, space_target(&acc_key), accept_in).await)
        .await
        .unwrap();
    state
        .run_write(async |w| return_task(w, bob, space_target(&ret_key), return_in).await)
        .await
        .unwrap();
    state
        .run_write(async |w| decline_task(w, bob, space_target(&dec_key), decline_in).await)
        .await
        .unwrap();
    (acc_key, ret_key, dec_key, dup_key)
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario helper opens Result request as the person on Done task"
)]
async fn finish_and_ask_review_on_delivered_by_alice(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob: &Caller,
) -> lorebay_core::TaskWrite {
    let delivered =
        create_and_finish_review(state, &fixture.agent, SPACE, "Return target", false).await;
    state
        .run_write(async |write| {
            review_task(
                write,
                &fixture.person,
                space_target(&delivered.read.task.key),
                ReviewTaskInput {
                    reviewer: Some(ReviewerRef::IdOrUsername(bob.person_id.clone())),
                },
            )
            .await
        })
        .await
        .unwrap();
    delivered
}

fn space_target(key: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: Some(SPACE),
        task_id: key,
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts verdict event payloads, recipients and zero free text"
)]
async fn assert_recorded_verdict_events(
    fixture: &helpers::Fixture,
    keys: (&str, &str, &str, &str),
) {
    let mut events = Vec::new();
    for (kind, operation) in [
        ("task.finished", "FinishTask"),
        ("task.accepted", "AcceptTask"),
        ("task.returned", "ReturnTask"),
        ("task.declined", "DeclineTask"),
        ("request.resolved", "AcceptTask"),
        ("request.resolved", "ReturnTask"),
    ] {
        events.extend(
            helpers::wait_for_events(&fixture.database, 1, |event| {
                event.kind.as_str() == kind
                    && event.operation.as_str() == operation
                    && (kind != "task.finished"
                        || event.refs.record.as_ref().and_then(|r| r.key.as_deref())
                            == Some(keys.3))
            })
            .await
            .unwrap(),
        );
    }
    assert_verdict_event_shapes(fixture, &events, keys);
    assert_resolved_event_recipients(fixture, &events);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts task verdict events and absence of free text"
)]
fn assert_verdict_event_shapes(
    fixture: &helpers::Fixture,
    events: &[lorebay_core::Event],
    (acc_key, ret_key, dec_key, dup_key): (&str, &str, &str, &str),
) {
    let alice_uuid = uuid::Uuid::parse_str(&fixture.person.person_id).unwrap();
    let agent_id = fixture.agent.agent.as_ref().unwrap().id.clone();
    let dup_uuid = events
        .iter()
        .find(|e| {
            e.kind == TASK_FINISHED.name
                && e.refs.record.as_ref().and_then(|r| r.key.as_deref()) == Some(dup_key)
        })
        .and_then(|e| e.refs.record.as_ref().map(|r| r.id))
        .unwrap();
    let accepted = events
        .iter()
        .find(|e| e.kind == TASK_ACCEPTED.name)
        .unwrap();
    assert_eq!(accepted.operation, "AcceptTask");
    assert_eq!(accepted.refs.version, Some(1));
    assert_eq!(
        accepted.states,
        Some(States {
            before: Some("unreviewed".into()),
            after: Some("accepted".into())
        })
    );
    assert_eq!(accepted.recipients, [alice_uuid]);
    assert_eq!(accepted.metadata["agent"], agent_id);
    assert_eq!(accepted.metadata["verdict"], "accepted");
    assert_eq!(accepted.metadata["own_party"], false);
    assert_eq!(
        accepted.refs.record.as_ref().and_then(|r| r.key.as_deref()),
        Some(acc_key)
    );

    let returned = events
        .iter()
        .find(|e| e.kind == TASK_RETURNED.name)
        .unwrap();
    assert_eq!(returned.operation, "ReturnTask");
    assert_eq!(returned.recipients, [alice_uuid]);
    assert_eq!(returned.metadata["tag"], "needs_evidence");
    assert!(
        !serde_json::to_string(returned)
            .unwrap()
            .contains("Secret sensitive return note")
    );
    assert_eq!(
        returned.refs.record.as_ref().and_then(|r| r.key.as_deref()),
        Some(ret_key)
    );

    let declined = events
        .iter()
        .find(|e| e.kind == TASK_DECLINED.name)
        .unwrap();
    assert_eq!(declined.operation, "DeclineTask");
    assert_eq!(declined.metadata["reason"], "duplicate");
    assert_eq!(declined.metadata["of"], dup_uuid.to_string());
    assert_eq!(declined.recipients, [alice_uuid]);
    assert_eq!(
        declined.refs.record.as_ref().and_then(|r| r.key.as_deref()),
        Some(dec_key)
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts request.resolved recipient policy for agent vs person asks"
)]
fn assert_resolved_event_recipients(fixture: &helpers::Fixture, events: &[lorebay_core::Event]) {
    let alice_uuid = uuid::Uuid::parse_str(&fixture.person.person_id).unwrap();
    let resolved_accept = events
        .iter()
        .find(|e| e.kind == REQUEST_RESOLVED.name && e.operation == "AcceptTask")
        .unwrap();
    assert!(resolved_accept.recipients.is_empty());
    let resolved_return = events
        .iter()
        .find(|e| e.kind == REQUEST_RESOLVED.name && e.operation == "ReturnTask")
        .unwrap();
    assert_eq!(resolved_return.recipients, [alice_uuid]);
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts superseding chain, stale zero-event refusal and explicit delete cleanup"
)]
async fn assert_verdict_supersede_and_delete(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob: &Caller,
    (acc_key, dec_key, dup_key): (&str, &str, &str),
) {
    state
        .run_write(async |w| {
            return_task(
                w,
                bob,
                space_target(acc_key),
                ReturnTaskInput::builder()
                    .version(1)
                    .reason(TaskReason::try_from("Need extra check".to_owned()).unwrap())
                    .review_revision(1)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |w| {
            decline_task(
                w,
                &fixture.person,
                space_target(acc_key),
                DeclineTaskInput::builder()
                    .version(1)
                    .reason(TaskDeclineReason::NotNeeded)
                    .review_revision(2)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let read = read_task(state, &fixture.person, SPACE, acc_key, None)
        .await
        .unwrap();
    assert_eq!(read.task.verdicts.len(), 3);
    assert_eq!(read.task.review, Some(TaskReviewState::Declined));
    assert_stale_zero_events_and_delete(state, fixture, bob, (acc_key, dec_key, dup_key)).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts stale verdict emits 0 events and delete_task cleans verdicts"
)]
async fn assert_stale_zero_events_and_delete(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob: &Caller,
    (acc_key, dec_key, dup_key): (&str, &str, &str),
) {
    let stale = state
        .run_write(async |w| {
            accept_task(
                w,
                bob,
                space_target(acc_key),
                AcceptTaskInput::builder().version(1).build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(stale.code(), "request.already_decided");
    let verdict_events = |e: &lorebay_core::Event| {
        matches!(
            e.kind.as_str(),
            "task.accepted" | "task.returned" | "task.declined"
        )
    };
    let count = helpers::wait_for_events(&fixture.database, 5, verdict_events)
        .await
        .unwrap()
        .into_iter()
        .filter(verdict_events)
        .count();
    assert_eq!(count, 5);
    let outline = async |since: Option<String>| {
        let since = since.map(lorebay_core::PageArgument::Text);
        let input = TaskOutlineInput::builder().since(since).build();
        read_task_outline(state, &fixture.person, SPACE, dec_key, input).await
    };
    let declined = outline(None).await.unwrap().revision;
    outline(Some(declined.clone())).await.unwrap();
    for key in [dup_key, dec_key] {
        state
            .run_write(async |w| delete_task(w, &fixture.person, space_target(key)).await)
            .await
            .unwrap();
        if key == dup_key {
            wait_for_outline("the outline reset", async || {
                outline(Some(declined.clone())).await.err()
            })
            .await;
        }
        let err = read_task(state, &fixture.person, SPACE, key, None)
            .await
            .unwrap_err();
        assert_eq!(err.code(), "task.not_found");
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts returned group survives 7-day done window"
)]
async fn assert_returned_survives_done_window(
    state: &LibraryState,
    fixture: &helpers::Fixture,
    bob: &Caller,
    clock: &task_claims::StepClock,
    t_ret_key: &str,
) {
    let acc_expire =
        create_and_finish_review(state, &fixture.agent, SPACE, "Expire done", false).await;
    state
        .run_write(async |w| {
            accept_task(
                w,
                bob,
                space_target(&acc_expire.read.task.key),
                AcceptTaskInput::builder().version(1).build(),
            )
            .await
        })
        .await
        .unwrap();
    clock.advance(8 * 86_400);
    let q = TaskGroupQuery {
        filters: filters(None),
        group: None,
        without_prompt: false,
    };
    let listed = list_task_groups(state, &fixture.person, SPACE, page(), q)
        .await
        .unwrap();
    let groups = listed.groups.as_ref().unwrap();
    let returned = groups
        .iter()
        .find(|g| g.group == TaskGroup::Returned)
        .unwrap();
    let done = groups.iter().find(|g| g.group == TaskGroup::Done).unwrap();
    assert!(returned.count >= 1);
    assert_eq!(done.count, 0);
    assert!(
        listed
            .items
            .iter()
            .any(|i| i.key == t_ret_key && i.group == Some(TaskGroup::Returned))
    );
    let expired = read_task(
        state,
        &fixture.person,
        SPACE,
        &acc_expire.read.task.key,
        None,
    )
    .await
    .unwrap();
    assert_eq!(expired.task.group, None);
    let retained = read_task(state, &fixture.person, SPACE, t_ret_key, None)
        .await
        .unwrap();
    assert_eq!(retained.task.group, Some(TaskGroup::Returned));
}

#[tokio::test]
async fn cancel_task_bounds_composed_name_when_reason_is_lowered() {
    with_postgres(async |fixture| assert_bounded_stop_reason(fixture).await).await;
    with_sqlite(async |fixture, _| assert_bounded_stop_reason(fixture).await).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario setup and API assertions fail the test"
)]
async fn assert_bounded_stop_reason(fixture: &helpers::Fixture) {
    fixture.space().await;
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::change_person_with_role(
                write,
                &fixture.person.tenant_id,
                fixture.person.person_id(),
                lorebay_core::PersonChange::builder()
                    .details(PersonDetails::new("alice".into(), "n".repeat(300)).unwrap())
                    .role(lorebay_core::RoleChange::Unchanged)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let state = fixture.state_with(Gates {
        texts: Some(lorebay_core::TextSettings {
            reason: 200,
            ..Default::default()
        }),
        ..Default::default()
    });
    let task = new_task(&state, &fixture.agent, "Stop this work").await;
    state
        .run_write(async |write| {
            cancel_task(
                write,
                &fixture.agent,
                target(&task),
                lorebay_core::CancelTaskInput::builder()
                    .reason(lorebay_core::TaskCancelReason::Agent {
                        code: lorebay_core::TaskCancelCode::Stopped,
                        words: TaskReason::try_from("Stop".to_owned()).unwrap(),
                        of: None,
                    })
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let task = read_task(&state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap()
        .task;
    assert_eq!(task.state, TaskState::Canceled);
    let reason = task.state_reason.unwrap();
    assert!(reason.starts_with("stopped by "), "{reason}");
    assert_eq!(reason.chars().count(), 200);
    assert!(reason.contains('…'), "{reason}");
}
