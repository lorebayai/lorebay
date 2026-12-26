use crate::request_reads::RequestReadExt;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use futures_util::future::BoxFuture;
use lorebay_core::{
    AGENT_RENAMED, AgentAdmissionInput, AllowAll, Allowance, CallContext, CallTarget, Caller,
    CallerPolicy, Checkpoint, CreatedTask, HistoryPageInput, LibraryState, NewCheckpoint, NewSpace,
    NewTask, PageArgument, TASK_CHECKPOINT_ADDED, TASK_STARTED, TargetKind, TaskEnding, TaskError,
    TaskFinishInput, TaskGroup, TaskInclude, TaskOutline, TaskOutlineChapterState,
    TaskOutlineContent, TaskOutlineHeaderField, TaskOutlineInput, TaskOutlineObject,
    TaskResultDraft, TaskResultInput, TaskReviewState, TaskState, TaskSummary, TaskTitle,
    add_checkpoint, agent_join_code, answer_request, ask_question, claim_task,
    create_space_as_owner, create_task, finish_task, plan_task, read_task, read_task_history,
    read_task_outline, rename_agent_memberships, resolve_space,
};
use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::json;

use super::agent_file_stores::support::FixedClock;
use super::helpers::{
    Fixture, Gates, RefuseRead, SPACE, append, new_task, target, wait_for_events, with_postgres,
    with_sqlite,
};
use super::{saved_outline, wait_for_outline};

#[expect(
    clippy::unwrap_used,
    reason = "integration fixture assertions must fail the scenario"
)]
mod text;

#[tokio::test]
async fn read_task_outline_walks_chapters_with_one_revision() {
    with_postgres(check_chapters).await;
    with_sqlite(async |fixture, _| check_chapters(fixture).await).await;
}

#[tokio::test]
async fn read_task_outline_checks_access_before_arguments() {
    with_postgres(check_access).await;
    with_sqlite(async |fixture, _| check_access(fixture).await).await;
}

#[tokio::test]
async fn read_task_outline_lists_waiting_children_in_plan_order() {
    with_postgres(check_waiting_children).await;
    with_sqlite(async |fixture, _| check_waiting_children(fixture).await).await;
}

#[tokio::test]
async fn read_task_outline_resumes_from_committed_prefix() {
    with_postgres(check_committed_prefix).await;
}

#[tokio::test]
async fn read_task_cuts_newest_checkpoint_when_it_alone_is_too_long() {
    with_postgres(check_cut_checkpoint).await;
    with_sqlite(async |fixture, _| check_cut_checkpoint(fixture).await).await;
}

async fn check_cut_checkpoint(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Long notes").await;
    append(&fixture.state, &fixture.agent, &task, "Older").await;
    // A line break takes two places in JSON, so the room can't be counted in characters.
    let body = "é\n".repeat(10_000);
    let newest = NewCheckpoint {
        spend: None,
        headline: "Newest".to_owned().try_into().unwrap(),
        body: Some(body.clone().try_into().unwrap()),
        steps: None,
        result: None,
    };
    fixture
        .state
        .run_write(async |write| add_checkpoint(write, &fixture.agent, target(&task), newest).await)
        .await
        .unwrap();

    let include = Some(TaskInclude::Preview(json_size));
    let read = read_task(&fixture.state, &fixture.agent, SPACE, &task.key, include)
        .await
        .unwrap();

    let preview = read.preview.unwrap();
    assert_eq!((preview.items.len(), preview.omitted), (1, 1));
    assert!(body.starts_with(preview.items[0].body.as_deref().unwrap()));
    let answer = serde_json::to_value(&preview).unwrap();
    assert!(answer["body_cut"].is_string());
    let used = answer.to_string().chars().count();
    let limit = lorebay_core::AgentSettings::default().checkpoint_preview;
    assert!(used <= limit, "{used}");
    assert!(used > limit - 10, "{used}");
    let page = HistoryPageInput::builder().build();
    let history = read_task_history(&fixture.state, &fixture.agent, target(&task), page)
        .await
        .unwrap();
    assert_eq!(history.items.last().unwrap().body.as_ref(), Some(&body));
}

fn json_size(checkpoint: &Checkpoint) -> anyhow::Result<usize> {
    Ok(serde_json::to_string(checkpoint)?.chars().count())
}

async fn check_committed_prefix(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Interleaved checkpoints").await;
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == TASK_STARTED.name
    })
    .await
    .unwrap();
    let state = &fixture.state;
    let before = read(fixture, state, &task, None, None).await;
    let held = fixture.database.begin().await.unwrap();
    // Assign the earlier XID before either checkpoint gets a sequence.
    held.query_one(Query::select().expr(Func::cust(Alias::new("pg_current_xact_id"))))
        .await
        .unwrap();
    let later = append(state, &fixture.agent, &task, "Later transaction").await;
    let earlier = add_earlier_checkpoint(fixture, &task, &held).await;
    let empty = saved_outline(fixture, state, &task, Some(&before.revision))
        .await
        .unwrap();
    assert!(empty.objects.is_empty());
    let saved = read(fixture, state, &task, None, None).await;
    let mut merged = chapter_checkpoints(fixture, &task, &saved).await;
    assert!(merged.contains_key(&later.checkpoint.id));
    state
        .finish_write(held, &earlier.records, earlier.rate_limit_reservation)
        .await
        .unwrap();
    let changes = wait_for_outline("the later checkpoint", async || {
        let page = saved_outline(fixture, state, &task, Some(&empty.revision))
            .await
            .unwrap();
        let changes = checkpoints(page.objects);
        changes
            .contains_key(&later.checkpoint.id)
            .then_some(changes)
    })
    .await;
    assert!(changes.contains_key(&earlier.value.checkpoint.id));
    let from_full = saved_outline(fixture, state, &task, Some(&saved.revision))
        .await
        .unwrap();
    assert_eq!(changes, checkpoints(from_full.objects));
    merged.extend(changes);
    let fresh = read(fixture, state, &task, None, None).await;
    assert_eq!(merged, chapter_checkpoints(fixture, &task, &fresh).await);
}

async fn add_earlier_checkpoint(
    fixture: &Fixture,
    task: &CreatedTask,
    held: &DatabaseTransaction,
) -> lorebay_core::WriteOutcome<lorebay_core::CheckpointAdded> {
    fixture
        .state
        .run_write_in_transaction(held, async |write| {
            add_checkpoint(
                write,
                &fixture.agent,
                target(task),
                NewCheckpoint {
                    spend: None,
                    headline: "Earlier transaction".to_owned().try_into().unwrap(),
                    body: None,
                    steps: None,
                    result: None,
                },
            )
            .await
        })
        .await
        .unwrap()
}

async fn chapter_checkpoints(
    fixture: &Fixture,
    task: &CreatedTask,
    outline: &TaskOutline,
) -> BTreeMap<String, (i64, serde_json::Value)> {
    let mut objects = Vec::new();
    for chapter in outline.chapters.iter().skip(1) {
        let input = TaskOutlineInput::builder()
            .chapter(text(&chapter.number.to_string()))
            .build();
        let page = read_task_outline(&fixture.state, &fixture.person, SPACE, &task.key, input)
            .await
            .unwrap();
        objects.extend(page.objects);
    }
    checkpoints(objects)
}

fn checkpoints(objects: Vec<TaskOutlineObject>) -> BTreeMap<String, (i64, serde_json::Value)> {
    objects
        .into_iter()
        .filter_map(|object| {
            let TaskOutlineContent::Checkpoint(checkpoint) = object.content else {
                return None;
            };
            Some((
                object.id,
                (object.chapter, serde_json::to_value(checkpoint).unwrap()),
            ))
        })
        .collect()
}

async fn check_waiting_children(fixture: &Fixture) {
    fixture.space().await;
    let start = SystemTime::now();
    let task = fixture.task("Parent").await;
    let first = plan_child(fixture, &at(fixture, start + Duration::from_secs(1)), &task).await;
    let second = plan_child(fixture, &at(fixture, start + Duration::from_secs(2)), &task).await;
    let state = at(fixture, start + Duration::from_secs(3));
    let second_wait = wait_on_child(fixture, &state, &second).await;
    let first_wait = wait_on_child(fixture, &state, &first).await;
    let outline = read(fixture, &state, &task, None, None).await;
    let children = outline.header.unwrap().children;
    let waits = children
        .iter()
        .map(|child| {
            let wait = child.waiting_request.as_ref().unwrap().expect_full();
            assert_eq!(wait.waits_on.as_ref().unwrap().id, fixture.person.person_id);
            (child.task_id.expose().as_str(), wait.id.as_str())
        })
        .collect::<Vec<_>>();
    assert_eq!(
        waits,
        [
            (first.task_id.expose().as_str(), first_wait.as_str()),
            (second.task_id.expose().as_str(), second_wait.as_str()),
        ]
    );
}

async fn wait_on_child(fixture: &Fixture, state: &LibraryState, child: &CreatedTask) -> String {
    state
        .run_write(async |write| claim_task(write, &fixture.agent, target(child)).await)
        .await
        .unwrap();
    state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                serde_json::from_value(
                    json!({"to": fixture.person.person_id, "task_id": child.task_id,
            "question": "Can I proceed?", "wait": true}),
                )
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap()
        .request
        .details
        .id
}

async fn check_chapters(fixture: &Fixture) {
    fixture.space().await;
    let start = SystemTime::now();
    let state = at(fixture, start);
    let task = new_task(&state, &fixture.agent, "Run").await;
    let started = read(fixture, &state, &task, None, None).await;
    assert_eq!(started.task_id, task.task_id.expose().as_str());
    assert_eq!(started.chapters[0].headline, "Starting");
    assert_eq!(started.chapters[0].state, TaskOutlineChapterState::Live);

    let checkpoint = checkpoint(fixture, &state, &task).await;
    let tied_at = UNIX_EPOCH + Duration::from_millis(u64::try_from(checkpoint.at).unwrap());
    let tied = at(fixture, tied_at);
    let child = plan_child_and_compare_claim(fixture, &tied, &task, &checkpoint.id).await;
    assert_unstarted(fixture, &tied, &child).await;
    let request = ask(fixture, &tied, &task).await;
    let after = at(fixture, tied_at + Duration::from_millis(5));
    let before_answer = read(fixture, &after, &task, None, None).await;
    assert_eq!(
        before_answer.header.as_ref().unwrap().waits[0].details.id,
        request
    );
    assert_tied_chapter(&before_answer, &child, &request, checkpoint.at);

    after
        .run_write(async |write| {
            answer_request(
                write,
                &fixture.person,
                SPACE,
                &request,
                serde_json::from_value(json!({"text": "Proceed"})).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    assert_request_policy_reset(
        fixture,
        &task,
        &request,
        before_answer.revision,
        tied_at + Duration::from_millis(5),
    )
    .await;
    let first = read(fixture, &after, &task, Some("2"), None).await;
    assert_eq!(first.chapters[0].headline, "First checkpoint");
    let later = at(fixture, tied_at + Duration::from_millis(10));
    append(&later, &fixture.agent, &task, "Second checkpoint").await;
    assert_walk(fixture, &later, &task, first, &request).await;

    let closed = finish_with_reviews(fixture, &later, (&task, &request), &child).await;
    assert_finished(&closed);
    assert_rename_resets_outline(fixture, &later, &task, &closed.revision).await;
}

async fn assert_rename_resets_outline(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    revision: &str,
) {
    let caller = &fixture.agent;
    let mut agent = caller.agent.clone().unwrap();
    agent.name = "Renamed agent".into();
    state
        .run_write(async |write| {
            let space = resolve_space(write.transaction(), caller, SPACE).await?;
            let code = agent_join_code(write.transaction(), &caller.tenant_id, &space.id).await?;
            write
                .begin_agent_join(caller, &space.id, &agent.name, false)
                .await?;
            let input = AgentAdmissionInput::builder()
                .agent(agent.clone())
                .code(code)
                .now(lorebay_types::now_millis()?)
                .graph_changed(true)
                .build();
            rename_agent_memberships(write, caller, input).await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == AGENT_RENAMED.name
    })
    .await
    .unwrap();
    assert!(matches!(
        saved_outline(fixture, state, task, Some(revision)).await,
        Err(TaskError::Validation { field: "since", .. })
    ));
    let fresh = read(fixture, state, task, None, None).await;
    assert_eq!(
        fresh.header.as_ref().unwrap().summary.agent_name.as_deref(),
        Some(agent.name.as_str())
    );
    let checkpoints = chapter_checkpoints(fixture, task, &fresh).await;
    assert_eq!(checkpoints.len(), 2);
    assert!(
        checkpoints
            .values()
            .all(|(_, row)| row["agent"]["name"] == agent.name)
    );
}

async fn assert_request_policy_reset(
    fixture: &Fixture,
    task: &CreatedTask,
    request: &str,
    revision: String,
    now: SystemTime,
) {
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == lorebay_core::REQUEST_RESOLVED.name
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == request)
    })
    .await
    .unwrap();
    let restricted = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(DenyRequest(request.to_owned()))),
        ..clock_gates(now)
    });
    let error = saved_outline(fixture, &restricted, task, Some(&revision))
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        TaskError::Validation { field: "since", .. }
    ));
    let fresh = read(fixture, &restricted, task, None, None).await;
    assert!(fresh.objects.iter().all(|object| object.id != request));
}

struct DenyRequest(String);

impl CallerPolicy for DenyRequest {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        Box::pin(async move {
            if matches!(call.target, CallTarget::Object(TargetKind::Request, id) if id == self.0) {
                RefuseRead {
                    operation: "get_request",
                    space_id: None,
                }
                .allow(transaction, call)
                .await
            } else {
                Ok(Allowance::Allowed)
            }
        })
    }
}

async fn finish_with_reviews(
    fixture: &Fixture,
    state: &LibraryState,
    (task, answered): (&CreatedTask, &str),
    child: &CreatedTask,
) -> TaskOutline {
    let reviewer = super::add_space_admin(fixture, "bob", "Bob").await;
    state
        .run_write(async |write| claim_task(write, &fixture.agent, target(child)).await)
        .await
        .unwrap();
    finish(fixture, state, child).await;
    wait_for_events(&fixture.database, 1, |event| event.kind == "task.finished")
        .await
        .unwrap();
    let before = read(fixture, state, task, None, None).await.revision;
    finish(fixture, state, task).await;
    wait_for_outline("the answered request's new task title", async || {
        let page = saved_outline(fixture, state, task, Some(&before));
        let objects = page.await.unwrap().objects;
        objects.iter().any(|row| row.id == answered).then_some(())
    })
    .await;
    let closed = read(fixture, state, task, None, None).await;
    let summary = &closed.header.as_ref().unwrap().summary;
    assert_to_review(summary, &reviewer);
    let child_summary = closed
        .objects
        .iter()
        .find_map(|object| match &object.content {
            TaskOutlineContent::Child(summary)
                if summary.task_id.expose() == child.task_id.expose() =>
            {
                Some(summary)
            }
            _ => None,
        })
        .unwrap();
    assert_to_review(child_summary, &reviewer);
    closed
}

fn assert_to_review(summary: &TaskSummary, reviewer: &str) {
    assert_eq!(summary.review, Some(TaskReviewState::Unreviewed));
    assert_eq!(summary.review_words.as_deref(), Some("to review"));
    assert_eq!(summary.review_revision, Some(0));
    assert_eq!(summary.group, Some(TaskGroup::ToReview));
    let request = summary.review_request.as_ref().unwrap().expect_full();
    assert_eq!(request.waits_on.as_ref().unwrap().id, reviewer);
}

fn assert_finished(closed: &TaskOutline) {
    assert_eq!(
        closed
            .chapters
            .iter()
            .map(|chapter| chapter.number)
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );
    assert!(
        closed
            .chapters
            .iter()
            .all(|chapter| chapter.state == TaskOutlineChapterState::Closed)
    );
    assert_eq!(
        closed.chapters[2].closed_at,
        closed.header.as_ref().unwrap().ended_at
    );
}

async fn check_access(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Readable").await;
    for (field, input) in [
        (
            "chapter",
            TaskOutlineInput::builder().chapter(text("99")).build(),
        ),
        (
            "limit",
            TaskOutlineInput::builder().limit(text("101")).build(),
        ),
        (
            "order",
            TaskOutlineInput::builder().order(text(" ")).build(),
        ),
        (
            "cursor",
            TaskOutlineInput::builder()
                .cursor(text("not a cursor"))
                .build(),
        ),
        (
            "limit",
            TaskOutlineInput::builder()
                .limit(PageArgument::Json(json!(["1", "2"])))
                .build(),
        ),
    ] {
        let error = read_task_outline(&fixture.state, &fixture.person, SPACE, &task.key, input)
            .await
            .unwrap_err();
        assert!(matches!(error, TaskError::Validation { field: actual, .. } if actual == field));
    }
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_task",
            space_id: None,
        })),
        ..Gates::default()
    });
    let bad = TaskOutlineInput::builder().chapter(text("bad")).build();
    for (state, key) in [(&denied, task.key.as_str()), (&fixture.state, "T-999")] {
        let error = read_task_outline(state, &fixture.person, SPACE, key, bad.clone())
            .await
            .unwrap_err();
        assert_eq!(error.code(), "task.not_found");
    }
}

fn assert_tied_chapter(outline: &TaskOutline, child: &CreatedTask, request: &str, at: i64) {
    assert_eq!(outline.chapters[0].closed_at, Some(at));
    assert_eq!(outline.chapters[0].count, 2);
    assert_eq!(outline.chapters[1].state, TaskOutlineChapterState::Live);
    let opening = &outline.objects[0];
    assert_eq!(
        (opening.chapter, opening.at, opening.id.as_str()),
        (1, at, request)
    );
    assert!(
        matches!(&opening.content, TaskOutlineContent::Request(record) if record.details.resolution.is_none())
    );
    let planned = &outline.objects[1];
    assert_eq!(
        (planned.chapter, planned.at, planned.id.as_str()),
        (1, at, child.task_id.expose().as_str())
    );
    assert!(
        matches!(&planned.content, TaskOutlineContent::Child(summary) if summary.state == TaskState::Planned)
    );
}

async fn assert_walk(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    first: TaskOutline,
    request: &str,
) {
    let cursor = first.next_cursor.unwrap();
    let wrong = TaskOutlineInput::builder()
        .chapter(text("1"))
        .cursor(text(&cursor))
        .build();
    let error = read_task_outline(state, &fixture.person, SPACE, &task.key, wrong)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        TaskError::Validation {
            field: "cursor",
            ..
        }
    ));
    let page = read(fixture, state, task, Some("2"), Some(&cursor)).await;
    assert_eq!(page.revision, first.revision);
    assert!(
        matches!(&page.objects[0].content, TaskOutlineContent::Checkpoint(checkpoint)
        if checkpoint.body.as_deref() == Some("Checkpoint body"))
    );
    let last = read(fixture, state, task, Some("2"), page.next_cursor.as_deref()).await;
    assert_eq!(last.revision, first.revision);
    assert_eq!(last.objects[0].chapter, 2);
    assert_eq!(last.objects[0].id, request);
    assert!(
        matches!(&last.objects[0].content, TaskOutlineContent::Outcome(record)
        if record.details.resolution.is_some())
    );
    assert!(last.next_cursor.is_none());
}

async fn assert_unstarted(fixture: &Fixture, state: &LibraryState, task: &CreatedTask) {
    let planned = read(fixture, state, task, None, None).await;
    assert_eq!(planned.task_id, task.task_id.expose().as_str());
    assert_eq!(planned.header.unwrap().summary.state, TaskState::Planned);
    assert!(planned.chapters.is_empty());
    assert!(planned.objects.is_empty());
}

async fn read(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    chapter: Option<&str>,
    cursor: Option<&str>,
) -> TaskOutline {
    let input = TaskOutlineInput::builder()
        .chapter(chapter.map(text))
        .cursor(cursor.map(text))
        .limit(chapter.map(|_| text("1")))
        .build();
    read_task_outline(state, &fixture.person, SPACE, &task.key, input)
        .await
        .unwrap()
}

pub(super) async fn checkpoint(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
) -> lorebay_core::Checkpoint {
    state
        .run_write(async |write| {
            add_checkpoint(
                write,
                &fixture.agent,
                target(task),
                NewCheckpoint {
                    spend: None,
                    headline: "First checkpoint".to_owned().try_into().unwrap(),
                    body: Some("Checkpoint body".to_owned().try_into().unwrap()),
                    steps: None,
                    result: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .checkpoint
}

async fn plan_child_and_compare_claim(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    checkpoint: &str,
) -> CreatedTask {
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == TASK_CHECKPOINT_ADDED.name
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|row| row.id.to_string() == checkpoint)
    })
    .await
    .unwrap();
    let before = read(fixture, state, task, None, None).await;
    let child = plan_child(fixture, state, task).await;
    let delta = wait_for_outline("the planned child", async || {
        let page = saved_outline(fixture, state, task, Some(&before.revision))
            .await
            .unwrap();
        page.objects
            .iter()
            .any(|row| row.id == child.task_id.expose().as_str())
            .then_some(page)
    })
    .await;
    let claim = |outline: TaskOutline| outline.header.unwrap().summary.claim.unwrap().lapses_at;
    assert!(
        delta
            .header_fields
            .as_ref()
            .unwrap()
            .contains(&TaskOutlineHeaderField::Summary)
    );
    let fresh = claim(read(fixture, state, task, None, None).await);
    assert!(fresh > claim(before));
    assert_eq!(claim(delta), fresh);
    child
}

pub(super) async fn plan_child(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
) -> CreatedTask {
    state
        .run_write(async |write| {
            plan_task(
                write,
                &fixture.agent,
                SPACE,
                task.task_id.expose(),
                lorebay_core::TaskTitle::try_from("Child".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap()
}

async fn ask(fixture: &Fixture, state: &LibraryState, task: &CreatedTask) -> String {
    state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                serde_json::from_value(json!({
                    "to": fixture.person.person_id, "question": "Proceed?", "task_id": task.task_id
                }))
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap()
        .request
        .details
        .id
}

async fn finish(fixture: &Fixture, state: &LibraryState, task: &CreatedTask) {
    let finish = TaskFinishInput::builder()
        .title(Some("Finished run".to_owned().try_into().unwrap()))
        .result(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Done here".to_owned()))
                    .build(),
            )
            .unwrap(),
        )
        .review(Some(true))
        .ending(TaskEnding::Done)
        .build();
    state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), finish).await)
        .await
        .unwrap();
}

fn text(value: &str) -> PageArgument {
    PageArgument::Text(value.to_owned())
}

fn at(fixture: &Fixture, now: SystemTime) -> LibraryState {
    fixture.state_with(clock_gates(now))
}

fn clock_gates(now: SystemTime) -> Gates {
    Gates {
        clock: Some(Arc::new(FixedClock(now))),
        hash_key: Some(lorebay_types::HashKey::from_hex(&"a".repeat(64)).unwrap()),
        ..Gates::default()
    }
}

#[tokio::test]
async fn read_task_outline_refreshes_agent_open_count_across_spaces() {
    with_postgres(check_cross_space_agent_open_count).await;
    with_sqlite(async |fixture, _| check_cross_space_agent_open_count(fixture).await).await;
}

async fn check_cross_space_agent_open_count(fixture: &Fixture) {
    fixture.space().await;
    create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Side space".into(), Some("side".into())).unwrap(),
    )
    .await
    .unwrap();
    fixture.join_agent(&fixture.agent, "side").await;

    let task_a = fixture.task("Space A task").await;
    let task_b = fixture
        .state
        .run_write(async |write| {
            let input = NewTask::builder()
                .title(TaskTitle::try_from("Space B task".to_owned()).unwrap())
                .build();
            create_task(write, &fixture.agent, "side", input).await
        })
        .await
        .unwrap();

    ask_in_space(fixture, SPACE, &task_a, "Question 1").await;
    for idx in 2..=5 {
        ask_in_space(fixture, "side", &task_b, &format!("Question {idx}")).await;
    }
    let before = read(fixture, &fixture.state, &task_a, None, None).await;
    assert_eq!(
        before.header.as_ref().unwrap().waits[0]
            .details
            .agent_open_count,
        None
    );

    ask_in_space(fixture, "side", &task_b, "Question 6").await;
    wait_for_events(&fixture.database, 6, |event| {
        event.kind == lorebay_core::REQUEST_CREATED.name
    })
    .await
    .unwrap();
    let delta = saved_outline(fixture, &fixture.state, &task_a, Some(&before.revision))
        .await
        .unwrap();
    assert!(
        delta
            .header_fields
            .as_ref()
            .unwrap()
            .contains(&TaskOutlineHeaderField::Requests),
        "{:?}",
        delta.header_fields
    );
    assert_eq!(
        delta.header.unwrap().waits[0].details.agent_open_count,
        Some(6)
    );
}

async fn ask_in_space(fixture: &Fixture, space: &str, task: &CreatedTask, question: &str) {
    fixture
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                space,
                serde_json::from_value(json!({
                    "to": fixture.person.person_id,
                    "question": question,
                    "task_id": task.task_id
                }))
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();
}
