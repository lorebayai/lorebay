use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lorebay_core::{
    AcceptTaskInput, CancelTaskInput, CheckpointHeadline, CreatedTask, LibraryState, LinkAddress,
    NewAgentFileLink, NewCheckpoint, PageArgument, REQUEST_RESOLVED, RequestAnswer,
    ReturnTaskInput, TASK_ACCEPTED, TASK_CANCELED, TASK_CHANGED, TASK_CHECKPOINT_ADDED,
    TASK_CLAIMED, TASK_FINISHED, TASK_ITEM_VERIFIED, TASK_UNCLAIMED, TaskCancelCode,
    TaskCancelReason, TaskEnding, TaskError, TaskFinishInput, TaskOutlineText,
    TaskOutlineTextInput, TaskReason, TaskResultDraft, TaskResultInput, TaskReturnTag,
    TaskSettings, TaskTitle, VerifiedAgentOutcome, VerifiedItemInput, VerifyTaskInput, accept_task,
    add_checkpoint, answer_request, cancel_task, change_lapsed_claims, claim_task, finish_task,
    link_agent_file, read_task_outline_text, return_task, verify_task,
};

use super::super::super::helpers::{Fixture, Gates, SPACE, with_postgres, with_sqlite};
use super::super::super::task_claims::StepClock;
use super::{
    ask_on_task, assert_revision_reset, create_claimed_task, finish_with_headline, key_target,
    part_input, plan_child_task, read_all_parts, read_text, save_checkpoint, save_draft_decision,
    setup_parted_task, wait_kind,
};

async fn read_chapter(
    fixture: &Fixture,
    task: &CreatedTask,
    (chapter, revision): (i64, Option<&str>),
) -> Result<TaskOutlineText, TaskError> {
    let input = TaskOutlineTextInput::builder()
        .chapter(PageArgument::Text(chapter.to_string()))
        .revision(revision.map(|r| PageArgument::Text(r.to_owned())))
        .build();
    read_text(fixture, &fixture.agent, task, input).await
}

async fn cancel(fixture: &Fixture, task: &CreatedTask) {
    let input = CancelTaskInput::builder()
        .reason(TaskCancelReason::Agent {
            code: TaskCancelCode::NotNeeded,
            words: TaskReason::try_from("Stopped".to_owned()).unwrap(),
            of: None,
        })
        .build();
    fixture
        .state
        .run_write(async |w| cancel_task(w, &fixture.agent, key_target(task), input).await)
        .await
        .unwrap();
}

async fn take_up_again(fixture: &Fixture, task: &CreatedTask) {
    let input = ReturnTaskInput::builder()
        .version(1)
        .tag(TaskReturnTag::Incomplete)
        .reason(TaskReason::try_from("Needs more".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| return_task(w, &fixture.person, key_target(task), input).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| claim_task(w, &fixture.agent, key_target(task)).await)
        .await
        .unwrap();
}

async fn answer(fixture: &Fixture, request: &str) {
    let input = RequestAnswer::builder().text(Some("Ok".to_owned())).build();
    fixture
        .state
        .run_write(async |w| answer_request(w, &fixture.person, SPACE, request, input).await)
        .await
        .unwrap();
}

async fn save_checkpoint_draft(fixture: &Fixture, state: &LibraryState, task: &CreatedTask) {
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Draft so far".to_owned()))
            .build(),
    )
    .unwrap();
    let checkpoint = NewCheckpoint {
        spend: None,
        headline: CheckpointHeadline::try_from("With draft".to_owned()).unwrap(),
        body: None,
        steps: None,
        result: Some(result),
    };
    state
        .run_write(async |w| add_checkpoint(w, &fixture.agent, key_target(task), checkpoint).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn read_task_outline_text_refuses_live_chapter_after_task_finishes_or_is_canceled() {
    with_postgres(async |fixture| assert_live_chapter_of_ended_task(fixture).await).await;
    with_sqlite(async |fixture, _| assert_live_chapter_of_ended_task(fixture).await).await;
}

async fn assert_live_chapter_of_ended_task(fixture: &Fixture) {
    fixture.space().await;
    let finished = fixture.task("Finished while read").await;
    let canceled = fixture.task("Canceled while read").await;
    save_checkpoint(fixture, &fixture.agent, &finished, "Live step", None).await;
    save_checkpoint(fixture, &fixture.agent, &canceled, "Live step", None).await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;
    let finished_at = read_chapter(fixture, &finished, (2, None)).await.unwrap();
    let canceled_at = read_chapter(fixture, &canceled, (2, None)).await.unwrap();

    finish_with_headline(fixture, &finished, "v1").await;
    cancel(fixture, &canceled).await;
    wait_kind(fixture, 1, TASK_CANCELED.name).await;

    for (task, saved) in [(&finished, finished_at), (&canceled, canceled_at)] {
        let again = read_chapter(fixture, task, (2, Some(&saved.revision))).await;
        assert_revision_reset(again.unwrap_err());
    }
}

#[tokio::test]
async fn read_task_outline_text_refuses_live_chapter_after_claim_lapses() {
    with_postgres(async |fixture| assert_live_chapter_of_lapsed_claim(fixture).await).await;
    with_sqlite(async |fixture, _| assert_live_chapter_of_lapsed_claim(fixture).await).await;
}

async fn assert_live_chapter_of_lapsed_claim(fixture: &Fixture) {
    fixture.space().await;
    let parent = create_claimed_task(fixture, &fixture.agent, "Parent").await;
    let child = plan_child_task(fixture, &parent, "Planned then claimed").await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = TaskSettings::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(86_400))
        .build();
    let state = fixture.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        ..Default::default()
    });
    save_checkpoint_draft(fixture, &state, &child).await;
    wait_kind(fixture, 1, TASK_CHECKPOINT_ADDED.name).await;
    let chapter = TaskOutlineTextInput::builder()
        .chapter(PageArgument::Text("2".to_owned()))
        .build();
    let saved = read_task_outline_text(&state, &fixture.agent, key_target(&child), chapter)
        .await
        .unwrap();

    clock.advance(86_420);
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
    wait_kind(fixture, 1, TASK_UNCLAIMED.name).await;

    let chapter = TaskOutlineTextInput::builder()
        .chapter(PageArgument::Text("2".to_owned()))
        .revision(PageArgument::Text(saved.revision))
        .build();
    let again = read_task_outline_text(&state, &fixture.agent, key_target(&child), chapter).await;
    assert_revision_reset(again.unwrap_err());
}

#[tokio::test]
async fn read_task_outline_text_refuses_closed_chapter_after_child_is_taken_up_again() {
    with_postgres(async |fixture| assert_child_taken_up_again(fixture).await).await;
    with_sqlite(async |fixture, _| assert_child_taken_up_again(fixture).await).await;
}

async fn assert_child_taken_up_again(fixture: &Fixture) {
    fixture.space().await;
    let parent = create_claimed_task(fixture, &fixture.agent, "Parent").await;
    save_checkpoint(fixture, &fixture.agent, &parent, "Planning", None).await;
    let child = plan_child_task(fixture, &parent, "Child task").await;
    finish_with_headline(fixture, &child, "v1").await;
    save_checkpoint(fixture, &fixture.agent, &parent, "Moved on", None).await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;
    let saved = read_chapter(fixture, &parent, (2, None)).await.unwrap();
    assert!(saved.text.contains("Child task · Done"), "{}", saved.text);

    take_up_again(fixture, &child).await;
    wait_kind(fixture, 2, TASK_CLAIMED.name).await;

    let again = read_chapter(fixture, &parent, (2, Some(&saved.revision))).await;
    assert_revision_reset(again.unwrap_err());
    let fresh = read_chapter(fixture, &parent, (2, None)).await.unwrap();
    assert!(
        fresh.text.contains("Child task · Working"),
        "{}",
        fresh.text
    );
    assert_ne!(fresh.revision, saved.revision);
}

#[derive(Clone, Copy)]
enum ChildChange {
    Draft,
    Title,
    Wait,
}

#[tokio::test]
async fn read_task_outline_text_refuses_closed_chapter_after_child_draft_title_or_state_changes() {
    with_postgres(async |fixture| assert_child_changes(fixture).await).await;
    with_sqlite(async |fixture, _| assert_child_changes(fixture).await).await;
}

async fn assert_child_changes(fixture: &Fixture) {
    fixture.space().await;
    let mut checkpoints = 0;
    for change in [ChildChange::Draft, ChildChange::Title, ChildChange::Wait] {
        let parent = create_claimed_task(fixture, &fixture.agent, "Parent").await;
        save_checkpoint(fixture, &fixture.agent, &parent, "Planning", None).await;
        let child = plan_child_task(fixture, &parent, "Child task").await;
        save_checkpoint(fixture, &fixture.agent, &parent, "Moved on", None).await;
        checkpoints += 2;
        wait_kind(fixture, checkpoints, TASK_CHECKPOINT_ADDED.name).await;
        let saved = read_chapter(fixture, &parent, (2, None)).await.unwrap();

        match change {
            ChildChange::Draft => {
                save_checkpoint_draft(fixture, &fixture.state, &child).await;
                checkpoints += 1;
                wait_kind(fixture, checkpoints, TASK_CHECKPOINT_ADDED.name).await;
            }
            ChildChange::Title => {
                finish_under_title(fixture, &child, "Short").await;
                wait_kind(fixture, 1, TASK_FINISHED.name).await;
            }
            ChildChange::Wait => {
                ask_on_task(fixture, &child, "May I?", true).await;
                wait_kind(fixture, 1, TASK_CHANGED.name).await;
            }
        }

        let again = read_chapter(fixture, &parent, (2, Some(&saved.revision))).await;
        assert_revision_reset(again.unwrap_err());
    }
}

async fn finish_under_title(fixture: &Fixture, task: &CreatedTask, title: &str) {
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("v1".to_owned()))
            .build(),
    )
    .unwrap();
    let input = TaskFinishInput::builder()
        .title(TaskTitle::try_from(title.to_owned()).unwrap())
        .result(result)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, key_target(task), input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn read_task_outline_text_keeps_closed_chapter_of_working_task_after_appended_records() {
    with_postgres(async |fixture| assert_appends_keep_chapter(fixture).await).await;
    with_sqlite(async |fixture, _| assert_appends_keep_chapter(fixture).await).await;
}

async fn assert_appends_keep_chapter(fixture: &Fixture) {
    fixture.space().await;
    let task = create_claimed_task(fixture, &fixture.agent, "Appended to").await;
    save_checkpoint(fixture, &fixture.agent, &task, "First", None).await;
    let child = plan_child_task(fixture, &task, "Earlier child").await;
    save_draft_decision(fixture, &task, "Kept").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Second", None).await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;
    let saved = read_chapter(fixture, &task, (2, None)).await.unwrap();

    save_checkpoint(fixture, &fixture.agent, &task, "Third", None).await;
    save_checkpoint(fixture, &fixture.agent, &child, "Child step", None).await;
    plan_child_task(fixture, &task, "Later child").await;
    link_file(fixture, &task, "https://example.com/notes").await;
    let answered = ask_on_task(fixture, &task, "Which one?", false).await;
    answer(fixture, &answered).await;
    ask_on_task(fixture, &task, "May I go on?", true).await;
    wait_kind(fixture, 2, TASK_CHANGED.name).await;

    let again = read_chapter(fixture, &task, (2, Some(&saved.revision))).await;
    assert_eq!(again.unwrap().text, saved.text);
}

async fn link_file(fixture: &Fixture, task: &CreatedTask, address: &str) {
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| {
            link_agent_file(w, &fixture.agent, key_target(task), link).await?;
            Ok::<_, lorebay_core::AgentFileError>(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn read_task_outline_text_keeps_closed_chapter_of_done_task_after_check_and_verdicts() {
    with_postgres(async |fixture| assert_reviews_keep_chapter(fixture).await).await;
    with_sqlite(async |fixture, _| assert_reviews_keep_chapter(fixture).await).await;
}

async fn assert_reviews_keep_chapter(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Reviewed").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Work step", None).await;
    finish_with_check(fixture, &task).await;
    wait_kind(fixture, 1, TASK_FINISHED.name).await;
    let saved = read_chapter(fixture, &task, (2, None)).await.unwrap();

    let pass = VerifyTaskInput::builder().pass(true).build();
    fixture
        .state
        .run_write(async |w| verify_task(w, &fixture.person, key_target(&task), "V-1", pass).await)
        .await
        .unwrap();
    let accept = AcceptTaskInput::builder().version(1).build();
    fixture
        .state
        .run_write(async |w| accept_task(w, &fixture.person, key_target(&task), accept).await)
        .await
        .unwrap();
    wait_kind(fixture, 1, TASK_ITEM_VERIFIED.name).await;
    wait_kind(fixture, 1, TASK_ACCEPTED.name).await;

    let again = read_chapter(fixture, &task, (2, Some(&saved.revision))).await;
    assert_eq!(again.unwrap().text, saved.text);
    let fresh = read_chapter(fixture, &task, (2, None)).await.unwrap();
    assert_ne!(fresh.text, saved.text);
}

async fn finish_with_check(fixture: &Fixture, task: &CreatedTask) {
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Done work".to_owned()))
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Builds".to_owned())
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    let input = TaskFinishInput::builder()
        .result(result)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, key_target(task), input).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn read_task_outline_text_keeps_later_parts_after_task_is_canceled() {
    with_postgres(async |fixture| assert_later_part_after_cancel(fixture).await).await;
    with_sqlite(async |fixture, _| assert_later_part_after_cancel(fixture).await).await;
}

async fn assert_later_part_after_cancel(fixture: &Fixture) {
    let setup = setup_parted_task(fixture).await;
    let saved = read_all_parts(fixture, &setup.task, None).await;

    cancel(fixture, &setup.task).await;
    wait_kind(fixture, 1, TASK_CANCELED.name).await;

    let second = part_input(2, Some(&saved[0].revision));
    let again = read_text(fixture, &fixture.agent, &setup.task, second).await;
    assert_eq!(again.unwrap().text, saved[1].text);
}

#[tokio::test]
async fn read_task_outline_text_refuses_last_closed_chapter_after_waiting_child_request_changes() {
    with_postgres(async |fixture| assert_waiting_child_request_change(fixture).await).await;
    with_sqlite(async |fixture, _| assert_waiting_child_request_change(fixture).await).await;
}

async fn assert_waiting_child_request_change(fixture: &Fixture) {
    fixture.space().await;
    let parent = create_claimed_task(fixture, &fixture.agent, "Ended parent").await;
    save_checkpoint(fixture, &fixture.agent, &parent, "Work step", None).await;
    let child = plan_child_task(fixture, &parent, "Waiting child").await;
    let first_q = ask_on_task(fixture, &child, "First question?", true).await;
    let _second_q = ask_on_task(fixture, &child, "Second question?", true).await;
    finish_with_headline(fixture, &parent, "v1").await;
    wait_kind(fixture, 1, TASK_FINISHED.name).await;

    let saved = read_chapter(fixture, &parent, (2, None)).await.unwrap();
    assert!(saved.text.contains("waits on "), "{}", saved.text);

    answer(fixture, &first_q).await;
    wait_kind(fixture, 1, REQUEST_RESOLVED.name).await;

    let again = read_chapter(fixture, &parent, (2, Some(&saved.revision))).await;
    assert_revision_reset(again.unwrap_err());
}
