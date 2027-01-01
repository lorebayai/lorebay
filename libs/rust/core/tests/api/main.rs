use std::collections::BTreeSet;
use std::sync::Arc;

use futures_util::future::join_all;
use lorebay_core::{
    Caller, CheckpointBody, CheckpointHeadline, ConfidenceLevel, CreatedTask, DecisionInput,
    FileContentRead, LibraryState, NewCheckpoint, NewSpace, OpenNoteInput, OpenNoteKind,
    PersonDetails, ResultConfidence, ResultSection, ReviewTaskInput, ReviewerRef, SpaceRole,
    States, TASK_ITEM_VERIFIED, TaskChanges, TaskEnding, TaskError, TaskFinishInput,
    TaskGroupQuery, TaskInclude, TaskKeyword, TaskNote, TaskOutline, TaskOutlineInput, TaskReason,
    TaskResultDraft, TaskResultInput, TaskReviewState, TaskState, TaskTarget, TaskTextError,
    TaskTitle, TenantKind, VerifiedAgentOutcome, VerifiedItemInput, VerifiedItemState,
    VerifyTaskInput, add_checkpoint, add_person, add_space_member, cancel_task, change_task,
    create_space_for_agent, create_task, delete_task, finish_task, list_namespace_tasks,
    list_task_groups, plan_task, read_agent_file_content, read_agent_session_start_tasks,
    read_space, read_space_knowledge_part5, read_task, read_task_by_id, read_task_outline,
    review_task, verify_task,
};
use tokio::sync::{Barrier, mpsc};
use tokio::{task::yield_now, time::timeout};

use helpers::{
    Fixture, Gates, POSTGRES_CONNECTIONS, Pause, RefuseRead, SPACE, append, filters, new_task,
    next_pid, page, register, target, with_postgres, with_sqlite,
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
async fn create_space_for_agent_keeps_a_stored_agent_name_over_the_limit() {
    with_sqlite(async |fixture, _| {
        let mut agent = fixture.agent.clone();
        agent.agent.as_mut().unwrap().name = "a".repeat(101);
        let input = NewSpace::new("Team".to_owned(), None).unwrap();

        create_space_for_agent(&fixture.state, &agent, input, false)
            .await
            .unwrap();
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
                        used: Vec::new(),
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
        assert_task_ended_without_checkpoint(fixture, &task)
            .await
            .unwrap();
    })
    .await;
}

async fn assert_task_ended_without_checkpoint(
    fixture: &Fixture,
    task: &CreatedTask,
) -> Result<(), TaskError> {
    let read = read_task(
        &fixture.state,
        &fixture.person,
        SPACE,
        &task.key,
        Some(TaskInclude::Outline(page())),
    )
    .await?;
    assert_eq!(read.task.state, TaskState::Done);
    assert!(read.outline.is_some_and(|outline| outline.items.is_empty()));
    Ok(())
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
    helpers::with_sqlite(async |fixture, _| assert_task_and_child_rollback(fixture).await).await;
    with_postgres(assert_task_and_child_rollback).await;
}

#[tokio::test]
async fn delete_task_keeps_files_and_comments_when_product_rolls_back() {
    helpers::with_sqlite(async |fixture, _| assert_file_and_comment_rollback(fixture).await).await;
    with_postgres(assert_file_and_comment_rollback).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "fixture assertions must fail the rollback scenario"
)]
async fn assert_task_and_child_rollback(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("Rolled back task deletion").await;
    let id = task.task_id.expose();
    let title = helpers::title("Queued child");
    let child = fixture
        .state
        .run_write(async |w| plan_task(w, &fixture.agent, SPACE, id, title).await)
        .await
        .unwrap();
    let _checkpoint = append(&fixture.state, &fixture.agent, &task, "Kept").await;
    let outcome: anyhow::Result<()> = fixture
        .state
        .run_write(async |w| {
            delete_task(w, &fixture.person, target(&task)).await?;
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
    assert_eq!(
        fixture
            .read(&child)
            .await
            .task
            .parent
            .unwrap()
            .task_id
            .expose(),
        task.task_id.expose()
    );
    assert_eq!(
        (&read.task.key, &read.outline.unwrap().items[0].headline),
        (&task.key, &"Kept".to_owned())
    );
}

#[expect(
    clippy::unwrap_used,
    reason = "fixture assertions must fail the rollback scenario"
)]
async fn assert_file_and_comment_rollback(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("Rolled back file deletion").await;
    let registration = register(&fixture.state, &fixture.streams, &fixture.agent, &task).await;
    let agent_file = helpers::finish_registration(fixture, &task, registration).await;
    let thread = lorebay_core::CommentTarget {
        space: SPACE,
        record: lorebay_core::CommentRecordRef::File(&agent_file.key),
    };
    helpers::add_test_comment(fixture, thread).await;
    let outcome: anyhow::Result<()> = fixture
        .state
        .run_write(async |w| {
            delete_task(w, &fixture.person, target(&task)).await?;
            anyhow::bail!("product deliberately abandoned the write");
        })
        .await;
    assert_eq!(
        outcome.unwrap_err().to_string(),
        "product deliberately abandoned the write"
    );
    let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap();
    assert_eq!(read.files[0].key, agent_file.key);
    let read_req = FileContentRead {
        space: SPACE,
        key: &agent_file.key,
        range: None,
        version: None,
    };
    let content =
        read_agent_file_content(&fixture.state, &fixture.streams, &fixture.person, read_req)
            .await
            .unwrap();
    assert_eq!(agent_file_stores::support::bytes(content).await, b"result");
    assert_eq!(helpers::test_comment_count(fixture, thread).await, 1);
    fixture
        .state
        .run_write(async |w| delete_task(w, &fixture.person, target(&task)).await)
        .await
        .unwrap();
    let error = lorebay_core::list_comments(&fixture.state, &fixture.person, thread, page())
        .await
        .unwrap_err();
    assert!(matches!(error, lorebay_core::CommentError::NotFound));
}

#[tokio::test]
async fn get_task_fails_as_not_found_when_space_has_another_tenant() {
    helpers::with_sqlite(async |fixture, _| task_tenant_boundary(fixture).await).await;
    with_postgres(async |fixture| task_tenant_boundary(fixture).await).await;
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

#[tokio::test]
async fn change_task_refuses_over_limit_result_section() {
    with_sqlite(async |fixture, _| assert_result_section_limit(fixture).await).await;
    with_postgres(assert_result_section_limit).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "scenario asserts the result section limit"
)]
async fn assert_result_section_limit(fixture: &helpers::Fixture) {
    fixture.space().await;
    let task = fixture.task("Report").await;
    let over_cap = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .decisions(vec![
                DecisionInput::builder().choice("a".repeat(20_001)).build(),
            ])
            .build(),
    )
    .unwrap();
    let changes = TaskChanges::builder().result(Some(over_cap)).build();

    let error = fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, target(&task), changes).await)
        .await
        .unwrap_err();

    assert!(matches!(
        error,
        TaskError::ResultSectionTooLong {
            section: ResultSection::Decisions,
            actual: 20_001,
            limit: 20_000,
            ..
        }
    ));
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
    clippy::panic,
    reason = "the scenario reports the missing outline change on timeout"
)]
pub(crate) async fn wait_for_outline<T>(expected: &str, read: impl AsyncFn() -> Option<T>) -> T {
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
async fn verify_task_records_item_verified_event() {
    helpers::with_sqlite(async |fixture, _| verify_task_event_and_delete(fixture).await).await;
    with_postgres(async |fixture| verify_task_event_and_delete(fixture).await).await;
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

fn space_target(key: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: Some(SPACE),
        task_id: key,
    }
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

#[tokio::test]
async fn start_text_cuts_configured_title_and_keeps_stored_title() {
    with_sqlite(async |fixture, _| assert_start_text_cut(fixture).await).await;
    with_postgres(assert_start_text_cut).await;
}

#[expect(
    clippy::unwrap_used,
    reason = "the scenario asserts public API readback"
)]
async fn assert_start_text_cut(fixture: &helpers::Fixture) {
    fixture.space().await;
    let state = fixture.state_with(Gates {
        texts: Some(lorebay_core::TextSettings {
            cut_title: 50,
            ..Default::default()
        }),
        ..Default::default()
    });
    let title = "Launch milestones for the first customer group and their teams";
    let task = new_task(&state, &fixture.agent, title).await;
    let start = read_agent_session_start_tasks(&state, &fixture.agent)
        .await
        .unwrap();
    let cut = format!("{}…", title.chars().take(49).collect::<String>());
    assert!(start.text.contains(&cut), "{}", start.text);
    assert!(!start.text.contains(title));
    assert_eq!(
        read_task(&state, &fixture.person, SPACE, &task.key, None)
            .await
            .unwrap()
            .task
            .title,
        title
    );
}

#[tokio::test]
async fn former_member_task_list_marks_sponsor_and_person_former() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let resolver = Arc::new(helpers::TestCallerResolver::default());
        let state = fixture.state_with(helpers::Gates {
            caller: Some(resolver.clone()),
            ..helpers::Gates::default()
        });
        let (sam, _) =
            helpers::org_member(&state, &resolver, &fixture.person, "sam", &[SPACE]).await;
        let harbor = fixture.agent_named(&sam, "Harbor").await;
        let harbor_id = helpers::uid(harbor.agent().unwrap());
        let tenant_id = helpers::uid(&fixture.person.tenant_id);
        let sam_id = helpers::uid(sam.person_id());
        resolver.set_vendor_mark(
            tenant_id,
            harbor_id,
            lorebay_core::AgentVendorMark::builder()
                .vendor_name("Claude")
                .vendor_code(Some("claude".to_owned()))
                .strength(None)
                .sponsor_id(sam_id)
                .build(),
        );
        let task = new_task(&state, &harbor, "Former sponsor task").await;
        state
            .run_write(async |write| {
                lorebay_core::remove_person_as(write, &fixture.person, sam.person_id()).await
            })
            .await
            .unwrap();
        let listed = list_task_groups(
            &state,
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
        let row = listed
            .items
            .iter()
            .find(|item| item.key == task.key)
            .unwrap();
        assert!(row.person_former);
        let sponsor = &row.agent_mark.as_ref().unwrap().sponsor;
        assert_eq!(sponsor.id, sam_id);
        assert!(sponsor.former);
    })
    .await;
}

#[expect(
    clippy::unwrap_used,
    reason = "suggestion scenario setup and outcome assertions must fail the test"
)]
mod suggestions;
