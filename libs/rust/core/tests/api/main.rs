use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use futures_util::future::join_all;
use lorebay_core::{
    Caller, CheckpointBody, CheckpointHeadline, ConfidenceLevel, CreatedTask, DecisionInput,
    FileContentRead, LibraryState, NewCheckpoint, NewSpace, OpenNoteInput, OpenNoteKind,
    PageOptions, PersonDetails, ResultConfidence, ResultDeliverable, ResultSection,
    ReviewTaskInput, ReviewerRef, SpaceError, SpaceInputError, SpaceRole, States, TASK_FINISHED,
    TASK_ITEM_VERIFIED, TaskChanges, TaskEnding, TaskError, TaskFinishInput, TaskGroupQuery,
    TaskInclude, TaskKeyword, TaskNote, TaskOutline, TaskOutlineContent, TaskOutlineInput,
    TaskReason, TaskResultDraft, TaskResultInput, TaskReviewState, TaskState, TaskTarget,
    TaskTextError, TaskTitle, TenantKind, VerifiedAgentOutcome, VerifiedItemInput,
    VerifiedItemState, VerifyTaskInput, WriteOperation, add_checkpoint, add_person,
    add_space_member, cancel_task, change_task, create_space_for_agent, create_task, delete_task,
    finish_task, list_namespace_tasks, list_task_groups, plan_task, read_agent_file_content,
    read_agent_session_start_tasks, read_space, read_space_knowledge_part5, read_task,
    read_task_by_id, read_task_outline, read_task_results, review_task, verify_task,
};
use lorebay_http::PageSizes;
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, Query};
use tokio::sync::{Barrier, mpsc};
use tokio::{task::yield_now, time::timeout};

use helpers::{
    Gates, POSTGRES_CONNECTIONS, Pause, Records, RefuseRead, SPACE, append,
    complete as complete_agent_file, delete as remove_agent_file, filters, new_task, next_pid,
    now_millis, page, put, register, target, wait_until_after, with_postgres, with_sqlite,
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
    helpers::with_sqlite(async |fixture, _| assert_comment_delete_rollback(fixture).await).await;
    with_postgres(assert_comment_delete_rollback).await;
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
async fn change_task_preserves_fields_on_noop_and_records_real_versions() {
    helpers::with_sqlite(async |fixture, _| task_report_records(fixture).await).await;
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
    let writer = fixture.state_with(Gates::default());
    let before = saved_outline(fixture, state, task, None).await.unwrap();
    let file = &before.header.as_ref().unwrap().files[0].file;
    remove_agent_file(&writer, &fixture.person, target(task), &file.key)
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

#[tokio::test]
async fn finish_task_persists_many_short_verified_items() {
    helpers::with_sqlite(async |fixture, _| finish_many_short_verified_items(fixture).await).await;
    with_postgres(async |fixture| finish_many_short_verified_items(fixture).await).await;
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

fn space_target(key: &str) -> TaskTarget<'_> {
    TaskTarget {
        path_space: Some(SPACE),
        task_id: key,
    }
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
