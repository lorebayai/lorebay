use chrono::Utc;
use lorebay_core::{
    AGENT_RENAMED, AcceptTaskInput, AgentAdmissionInput, AskQuestion, Caller, CheckpointBody,
    CheckpointHeadline, CreatedTask, DecisionInput, Event, EventLog, EventWake, NewCheckpoint,
    NewKnowledgeEntry, NewSpace, NewTask, OpenNoteInput, PageArgument, PersonRequestContent,
    PersonRequestSource, PersonRequestTarget, REQUEST_CREATED, REQUEST_WITHDRAWN, RecordRef, Refs,
    RequestAnswer, ReturnTaskInput, ReviewTaskInput, ReviewerRef, TASK_ACCEPTED, TASK_CHANGED,
    TASK_CHECKPOINT_ADDED, TASK_CLAIMED, TASK_FINISHED, TASK_PLANNED, TASK_RETURNED,
    TASK_REVIEW_ASKED, TaskChanges, TaskEnding, TaskError, TaskFinishInput,
    TaskOutlineChapterState, TaskOutlineText, TaskOutlineTextInput, TaskReason, TaskResultDraft,
    TaskResultInput, TaskReturnTag, TaskTarget, TaskTitle, VerifiedAgentOutcome, VerifiedItemInput,
    accept_task, add_checkpoint, agent_join_code, answer_request, approve_person_request,
    ask_question, change_task, claim_task, create_space_as_owner, decode_task_id, finish_task,
    plan_task, read_person_request_by_proposal_id, read_task_outline_text,
    rename_agent_memberships, resolve_space, return_task, review_task, submit_person_request,
    withdraw_person_request,
};
use std::time::Duration;
use tokio::time::timeout;

use sea_orm::sea_query::{Alias, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use uuid::Uuid;

use super::super::helpers::{Fixture, SPACE, wait_for_events, with_postgres, with_sqlite};

mod parity;

fn key_target(task: &CreatedTask) -> TaskTarget<'_> {
    TaskTarget {
        path_space: Some(SPACE),
        task_id: &task.key,
    }
}

async fn read_text(
    fixture: &Fixture,
    caller: &Caller,
    task: &CreatedTask,
    input: TaskOutlineTextInput,
) -> Result<TaskOutlineText, TaskError> {
    read_task_outline_text(&fixture.state, caller, key_target(task), input).await
}

async fn save_checkpoint(
    fixture: &Fixture,
    caller: &Caller,
    task: &CreatedTask,
    headline: &str,
    body: Option<&str>,
) {
    let checkpoint = NewCheckpoint {
        headline: CheckpointHeadline::try_from(headline.to_owned()).unwrap(),
        body: body.map(|b| CheckpointBody::try_from(b.to_owned()).unwrap()),
        steps: None,
        result: None,
    };
    fixture
        .state
        .run_write(async |write| add_checkpoint(write, caller, key_target(task), checkpoint).await)
        .await
        .unwrap();
}

async fn ask_on_task(
    fixture: &Fixture,
    task: &CreatedTask,
    question: &str,
    blocking: bool,
) -> String {
    ask_as(fixture, &fixture.agent, task, question, blocking).await
}

async fn ask_as(
    fixture: &Fixture,
    agent: &Caller,
    task: &CreatedTask,
    question: &str,
    blocking: bool,
) -> String {
    let input: AskQuestion = serde_json::from_value(serde_json::json!({
        "to": fixture.person.person_id,
        "question": question,
        "task_id": task.task_id.expose(),
        "wait": blocking
    }))
    .unwrap();
    let asked = fixture
        .state
        .run_write(async |write| ask_question(write, agent, SPACE, input).await)
        .await
        .unwrap();
    asked.request.details.id
}

async fn propose_on_task(fixture: &Fixture, task: &CreatedTask, name: &str) -> String {
    propose_as(fixture, &fixture.agent, task, (name, "Content")).await
}

async fn propose_as(
    fixture: &Fixture,
    agent: &Caller,
    task: &CreatedTask,
    (name, content): (&str, &str),
) -> String {
    let entry =
        NewKnowledgeEntry::new(name.into(), None, "Summary".into(), content.into()).unwrap();
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                agent,
                PersonRequestSource::Task(key_target(task)),
                PersonRequestContent::Create {
                    entry,
                    rationale: Some("Need this entry".to_owned()),
                },
            )
            .await
        })
        .await
        .unwrap();
    submitted.proposal_ids[0].clone()
}

fn empty_input() -> TaskOutlineTextInput {
    TaskOutlineTextInput::builder().build()
}

fn part_input(part: usize, rev: Option<&str>) -> TaskOutlineTextInput {
    TaskOutlineTextInput::builder()
        .part(PageArgument::Text(part.to_string()))
        .revision(rev.map(|r| PageArgument::Text(r.to_owned())))
        .build()
}

#[tokio::test]
async fn read_task_outline_text_matches_across_readers_except_holder_marks() {
    with_postgres(async |fixture| assert_reader_marks(fixture).await).await;
    with_sqlite(async |fixture, _| assert_reader_marks(fixture).await).await;
}

async fn assert_reader_marks(fixture: &Fixture) {
    fixture.space().await;
    let second = fixture.agent_named(&fixture.person, "Second helper").await;
    let task = fixture.task("Compare reader marks").await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &task,
        "First step",
        Some("Started."),
    )
    .await;
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Initial check".to_owned()))
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("cargo test passes")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
                VerifiedItemInput::builder()
                    .what("clippy check")
                    .outcome(VerifiedAgentOutcome::Fail)
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    let changes = TaskChanges::builder().result(result).build();
    fixture
        .state
        .run_write(async |write| {
            change_task(write, &fixture.agent, key_target(&task), changes).await
        })
        .await
        .unwrap();
    wait_kind(fixture, 1, TASK_CHANGED.name).await;
    verify_reader_views(fixture, &second, &task).await;
}

async fn verify_reader_views(fixture: &Fixture, second: &Caller, task: &CreatedTask) {
    let person_view = read_text(fixture, &fixture.person, task, empty_input())
        .await
        .unwrap();
    let other_view = read_text(fixture, second, task, empty_input())
        .await
        .unwrap();
    let holder_view = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();

    let holder_name = format!("alice's {}", fixture.agent.agent.as_ref().unwrap().name);
    assert_eq!(person_view.kind, "task");
    assert_eq!(person_view.part, 1);
    assert_eq!(person_view.parts, 1);
    assert_eq!(person_view.chapters.len(), 2);
    assert_eq!(person_view.revision, other_view.revision);
    assert_eq!(person_view.revision, holder_view.revision);
    assert_eq!(person_view.text, other_view.text);
    assert_ne!(holder_view.text, person_view.text);
    assert!(holder_view.text.contains(" (you)"));
    assert!(holder_view.text.contains("you say it passes"));
    assert!(
        holder_view
            .text
            .contains(&format!("failure reported by {holder_name} (you)"))
    );
    assert!(!person_view.text.contains("(v0)"), "{}", person_view.text);
    assert!(
        person_view.text.contains("(so far)"),
        "{}",
        person_view.text
    );

    let stripped = holder_view.text.replace(" (you)", "").replace(
        "you say it passes",
        &format!("{holder_name} says it passes"),
    );
    assert_eq!(stripped, person_view.text);
}

#[tokio::test]
async fn read_task_outline_text_caps_at_8000_and_lists_all_chapters() {
    with_postgres(async |fixture| assert_long_task_cap(fixture).await).await;
    with_sqlite(async |fixture, _| assert_long_task_cap(fixture).await).await;
}

async fn assert_long_task_cap(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Long outline task").await;
    let body = "B".repeat(2_600);
    for idx in 1..=4 {
        let headline = format!("Chapter {idx} work");
        save_checkpoint(fixture, &fixture.agent, &task, &headline, Some(&body)).await;
    }
    let waiting_q = "Wait check: confirm deployment window";
    ask_on_task(fixture, &task, waiting_q, true).await;

    let whole = read_text(fixture, &fixture.agent, &task, empty_input())
        .await
        .unwrap();
    assert!(whole.text.chars().count() <= 8_000, "{}", whole.text.len());
    assert_eq!(whole.chapters.len(), 5);
    assert_eq!(whole.chapters[0].state, TaskOutlineChapterState::Closed);
    assert_eq!(whole.chapters[4].state, TaskOutlineChapterState::Live);
    assert!(whole.text.contains(waiting_q));
    let named = whole
        .text
        .split("omitted · ask for chapter ")
        .nth(1)
        .and_then(|s| s.lines().next())
        .unwrap();

    let ch = read_text(
        fixture,
        &fixture.agent,
        &task,
        TaskOutlineTextInput::builder()
            .chapter(PageArgument::Text(named.to_owned()))
            .build(),
    )
    .await
    .unwrap();
    assert!(ch.text.contains(&body));
    assert_eq!(ch.chapters.len(), 5);
}

struct PartedSetup {
    task: CreatedTask,
    questions: Vec<(String, String)>,
    proposal_id: String,
    proposal_name: String,
}

async fn setup_parted_task(fixture: &Fixture) -> PartedSetup {
    fixture.space().await;
    let task = fixture.task("Parted outline task").await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &task,
        "Working chapter",
        Some("Initial notes"),
    )
    .await;

    let mut questions = Vec::new();
    for idx in 1..=5 {
        let prefix = format!("Q{idx}: ");
        let body = format!(
            "{prefix}{}",
            char::from(b'a' + u8::try_from(idx).unwrap())
                .to_string()
                .repeat(1_990)
        );
        let id = ask_on_task(fixture, &task, &body, idx == 1).await;
        questions.push((id, body));
    }
    let proposal_name = "Parted guide entry".to_owned();
    let proposal_id = propose_on_task(fixture, &task, &proposal_name).await;
    wait_for_events(&fixture.database, 6, |e| e.kind == REQUEST_CREATED.name)
        .await
        .unwrap();
    PartedSetup {
        task,
        questions,
        proposal_id,
        proposal_name,
    }
}

async fn read_all_parts(
    fixture: &Fixture,
    task: &CreatedTask,
    rev: Option<&str>,
) -> Vec<TaskOutlineText> {
    read_parts_as(fixture, &fixture.agent, task, (None, rev)).await
}

async fn read_parts_as(
    fixture: &Fixture,
    caller: &Caller,
    task: &CreatedTask,
    (chapter, rev): (Option<i64>, Option<&str>),
) -> Vec<TaskOutlineText> {
    let input = |part: usize, rev: Option<&str>| {
        TaskOutlineTextInput::builder()
            .chapter(chapter.map(|n| PageArgument::Text(n.to_string())))
            .part(PageArgument::Text(part.to_string()))
            .revision(rev.map(|r| PageArgument::Text(r.to_owned())))
            .build()
    };
    let first = read_text(fixture, caller, task, input(1, rev))
        .await
        .unwrap();
    let mut parts = vec![first.clone()];
    for part_num in 2..=first.parts {
        let next = read_text(
            fixture,
            caller,
            task,
            input(part_num, Some(&first.revision)),
        )
        .await
        .unwrap();
        assert_eq!(next.revision, first.revision);
        assert_eq!(next.parts, first.parts);
        assert_eq!(next.part, part_num);
        parts.push(next);
    }
    parts
}

#[tokio::test]
async fn read_task_outline_text_keeps_older_parts_stable_across_new_activity() {
    with_postgres(async |fixture| assert_part_stability(fixture).await).await;
    with_sqlite(async |fixture, _| assert_part_stability(fixture).await).await;
}

async fn decide_question_and_proposal(fixture: &Fixture, q_id: &str, prop_id: &str) {
    let answer = RequestAnswer::builder()
        .text(Some("Proceed now".to_owned()))
        .build();
    let (parent, _) = read_person_request_by_proposal_id(&fixture.state, &fixture.person, prop_id)
        .await
        .unwrap();
    let hash = parent.details.proposals[0].hash.clone();
    fixture
        .state
        .run_write(async |write| answer_request(write, &fixture.person, SPACE, q_id, answer).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            approve_person_request(write, &fixture.person, SPACE, prop_id, (hash, None)).await
        })
        .await
        .unwrap();
}

async fn assert_part_stability(fixture: &Fixture) {
    let setup = setup_parted_task(fixture).await;
    let initial = read_all_parts(fixture, &setup.task, None).await;
    assert!(initial.len() >= 2);
    let rev = initial[0].revision.clone();
    for (_, q_body) in &setup.questions {
        assert!(initial.iter().any(|p| p.text.contains(q_body)));
    }
    assert!(
        initial
            .iter()
            .any(|p| p.text.contains(&setup.proposal_name))
    );

    decide_question_and_proposal(fixture, &setup.questions[0].0, &setup.proposal_id).await;
    ask_on_task(fixture, &setup.task, "Late follow-up question", false).await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &setup.task,
        "Second step",
        Some("More progress"),
    )
    .await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;

    let p1 = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(1, Some(&rev)),
    )
    .await
    .unwrap();
    let p2 = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap();
    assert_eq!(p1.text, initial[0].text);
    assert_eq!(p2.text, initial[1].text);
}

#[tokio::test]
async fn read_task_outline_text_refuses_stale_part_and_withdrawn_request_on_revision() {
    with_postgres(async |fixture| assert_part_refusals(fixture).await).await;
    with_sqlite(async |fixture, _| assert_part_refusals(fixture).await).await;
}

fn assert_revision_reset(err: TaskError) {
    assert!(
        matches!(
            err,
            TaskError::Validation {
                field: "revision",
                ref detail,
                ..
            } if detail == "Read the outline again."
        ),
        "{err:?}"
    );
}

async fn wait_kind(fixture: &Fixture, min: usize, kind: &str) {
    wait_for_events(&fixture.database, min, |e| e.kind == kind)
        .await
        .unwrap();
}

async fn assert_part_refusals(fixture: &Fixture) {
    let setup = setup_parted_task(fixture).await;
    let initial = read_all_parts(fixture, &setup.task, None).await;
    assert!(initial.len() >= 2);
    let rev = initial[0].revision.clone();
    let title = TaskTitle::try_from("Renamed task title".to_owned()).unwrap();
    let rename = TaskChanges::builder().title(title).build();
    fixture
        .state
        .run_write(async |w| change_task(w, &fixture.agent, key_target(&setup.task), rename).await)
        .await
        .unwrap();
    wait_kind(fixture, 2, TASK_CHANGED.name).await;

    let err = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(1, Some(&rev)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err);

    let p2 = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap();
    assert_eq!(p2.text, initial[1].text);

    let id = setup.questions[1].0.as_str();
    let target = PersonRequestTarget::Id(id);
    fixture
        .state
        .run_write(async |w| withdraw_person_request(w, &fixture.agent, target, None).await)
        .await
        .unwrap();
    wait_kind(fixture, 1, REQUEST_WITHDRAWN.name).await;

    let err2 = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err2);
}

#[tokio::test]
async fn read_task_outline_text_keeps_closed_chapter_same_after_later_work() {
    with_postgres(async |fixture| assert_closed_chapter_stable(fixture).await).await;
    with_sqlite(async |fixture, _| assert_closed_chapter_stable(fixture).await).await;
}

async fn assert_closed_chapter_stable(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Closed chapter task").await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &task,
        "First chapter",
        Some("Initial work"),
    )
    .await;
    let child = plan_child_task(fixture, &task, "Subtask in ch1").await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &child,
        "Child started",
        Some("Child step 1"),
    )
    .await;
    let prop_id = propose_on_task(fixture, &task, "Ch1 entry").await;
    save_draft_decision(fixture, &task, "Saved in chapter 1").await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &task,
        "Second chapter",
        Some("Later work"),
    )
    .await;
    let q_id = ask_on_task(fixture, &task, "Later question in ch3?", false).await;

    let ch2_query = TaskOutlineTextInput::builder()
        .chapter(PageArgument::Text("2".into()))
        .build();
    let ch2_before = read_text(fixture, &fixture.agent, &task, ch2_query.clone())
        .await
        .unwrap();
    assert_eq!(
        ch2_before.chapters[1].state,
        TaskOutlineChapterState::Closed
    );

    apply_later_chapter_events(fixture, &task, &child, &q_id, &prop_id).await;

    let ch2_after = read_text(fixture, &fixture.agent, &task, ch2_query)
        .await
        .unwrap();
    let section = |txt: &str| txt.split_once("\n\nChapter 2").unwrap().1.to_owned();
    assert_eq!(section(&ch2_after.text), section(&ch2_before.text));
}

async fn plan_child_task(fixture: &Fixture, parent: &CreatedTask, title: &str) -> CreatedTask {
    let title = TaskTitle::try_from(title.to_owned()).unwrap();
    let child = fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                &fixture.agent,
                SPACE,
                parent.task_id.expose(),
                NewTask::builder().title(title).build(),
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| claim_task(write, &fixture.agent, key_target(&child)).await)
        .await
        .unwrap();
    child
}

async fn save_draft_decision(fixture: &Fixture, task: &CreatedTask, choice: &str) {
    let draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Draft headline".to_owned()))
            .decisions(vec![DecisionInput::builder().choice(choice).build()])
            .build(),
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            change_task(
                write,
                &fixture.agent,
                key_target(task),
                TaskChanges::builder().result(draft).build(),
            )
            .await
        })
        .await
        .unwrap();
}

async fn apply_later_chapter_events(
    fixture: &Fixture,
    task: &CreatedTask,
    child: &CreatedTask,
    q_id: &str,
    prop_id: &str,
) {
    decide_question_and_proposal(fixture, q_id, prop_id).await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        child,
        "Child later step",
        Some("Child step 2"),
    )
    .await;
    let final_res = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished task".to_owned()))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Saved in chapter 1")
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    let finish_in = TaskFinishInput::builder()
        .result(final_res)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |write| {
            finish_task(write, &fixture.agent, key_target(task), finish_in).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn read_task_outline_text_ignores_unrelated_task_and_drops_planned_child() {
    with_postgres(async |fixture| assert_unrelated_and_planned_child(fixture).await).await;
    with_sqlite(async |fixture, _| assert_unrelated_and_planned_child(fixture).await).await;
}

async fn assert_unrelated_and_planned_child(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Main task").await;
    let unrelated = fixture.task("Unrelated task").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Main step", Some("Ready")).await;
    wait_kind(fixture, 1, TASK_CHECKPOINT_ADDED.name).await;
    let before = read_text(fixture, &fixture.agent, &task, empty_input())
        .await
        .unwrap();
    save_checkpoint(
        fixture,
        &fixture.agent,
        &unrelated,
        "Other step",
        Some("Noise"),
    )
    .await;
    plan_child_task(fixture, &task, "Child planned after rev").await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;
    wait_kind(fixture, 1, TASK_PLANNED.name).await;

    let at_rev = read_text(
        fixture,
        &fixture.agent,
        &task,
        part_input(1, Some(&before.revision)),
    )
    .await
    .unwrap();
    assert!(
        !at_rev.text.contains("Child planned after rev"),
        "{}",
        at_rev.text
    );
    assert_eq!(at_rev.text, before.text);
}

#[tokio::test]
async fn read_task_outline_text_drops_verdict_resolving_review_request() {
    with_postgres(async |fixture| assert_verdict_on_review_request(fixture).await).await;
    with_sqlite(async |fixture, _| assert_verdict_on_review_request(fixture).await).await;
}

async fn assert_verdict_on_review_request(fixture: &Fixture) {
    fixture.space().await;
    let accepted = finish_and_ask_review(fixture, "Accept review task").await;
    wait_kind(fixture, 1, TASK_REVIEW_ASKED.name).await;
    let before_accept = read_text(fixture, &fixture.agent, &accepted, empty_input())
        .await
        .unwrap();
    let accept_in = AcceptTaskInput::builder().version(1).build();
    fixture
        .state
        .run_write(async |w| {
            accept_task(w, &fixture.person, key_target(&accepted), accept_in).await
        })
        .await
        .unwrap();
    wait_kind(fixture, 1, TASK_ACCEPTED.name).await;
    let at_rev = read_text(
        fixture,
        &fixture.agent,
        &accepted,
        part_input(1, Some(&before_accept.revision)),
    )
    .await
    .unwrap();
    assert!(!at_rev.text.contains("Verdict on v1"), "{}", at_rev.text);

    let returned = finish_and_ask_review(fixture, "Return review task").await;
    wait_kind(fixture, 2, TASK_REVIEW_ASKED.name).await;
    let before_return = read_text(fixture, &fixture.agent, &returned, empty_input())
        .await
        .unwrap();
    let return_in = ReturnTaskInput::builder()
        .version(1)
        .tag(TaskReturnTag::Incomplete)
        .reason(TaskReason::try_from("Needs more checks".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| {
            return_task(w, &fixture.person, key_target(&returned), return_in).await
        })
        .await
        .unwrap();
    wait_kind(fixture, 1, TASK_RETURNED.name).await;
    let err = read_text(
        fixture,
        &fixture.agent,
        &returned,
        part_input(1, Some(&before_return.revision)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err);
}

async fn finish_and_ask_review(fixture: &Fixture, title: &str) -> CreatedTask {
    let task = fixture.task(title).await;
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Done work".to_owned()))
            .build(),
    )
    .unwrap();
    let finish_in = TaskFinishInput::builder()
        .result(result)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, key_target(&task), finish_in).await)
        .await
        .unwrap();
    let rev_in = ReviewTaskInput::builder()
        .reviewer(ReviewerRef::IdOrUsername(fixture.person.person_id.clone()))
        .build();
    fixture
        .state
        .run_write(async |w| review_task(w, &fixture.agent, key_target(&task), rev_in).await)
        .await
        .unwrap();
    task
}

#[tokio::test]
async fn read_task_outline_text_splits_oversized_waiting_request_without_loss() {
    with_postgres(async |fixture| assert_oversized_split_and_caps(fixture).await).await;
    with_sqlite(async |fixture, _| assert_oversized_split_and_caps(fixture).await).await;
}

async fn assert_oversized_split_and_caps(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Oversized request task").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Work", Some("Initial")).await;
    let border = "é—🚀".repeat(2_650);
    let q_body = format!("{}\n\n{}\n{}", "a".repeat(3_500), "b".repeat(3_500), border,);
    ask_on_task(fixture, &task, &q_body, true).await;
    wait_kind(fixture, 1, REQUEST_CREATED.name).await;

    let whole = read_all_parts(fixture, &task, None).await;
    assert!(whole.len() >= 2, "{}", whole.len());
    for part in &whole {
        assert!(
            part.text.chars().count() <= 8_000,
            "{}",
            part.text.chars().count()
        );
    }
    let joined_whole = rejoin_parts(&whole);
    assert!(
        joined_whole.contains(&q_body),
        "whole lost chars around split"
    );

    let ch2 = read_all_chapter_parts(fixture, &task, 2).await;
    assert!(ch2.len() >= 2, "{}", ch2.len());
    for part in &ch2 {
        assert!(
            part.text.chars().count() <= 8_000,
            "{}",
            part.text.chars().count()
        );
    }
    let joined_ch2 = rejoin_parts(&ch2);
    assert!(
        joined_ch2.contains(&q_body),
        "chapter lost chars around split"
    );
}

async fn read_all_chapter_parts(
    fixture: &Fixture,
    task: &CreatedTask,
    chapter: i64,
) -> Vec<TaskOutlineText> {
    read_parts_as(fixture, &fixture.agent, task, (Some(chapter), None)).await
}

fn rejoin_parts(parts: &[TaskOutlineText]) -> String {
    parts
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let mut s = p
                .text
                .split_once("\n\n")
                .map_or(p.text.as_str(), |(_, rest)| rest);
            if idx + 1 < parts.len() {
                s = s.rsplit_once("\n\n").map_or(s, |(head, _)| head);
            }
            s.replace("\n(continued in next part)", "")
                .replace("(continued from previous part)\n", "")
        })
        .collect::<Vec<_>>()
        .join("")
}

#[tokio::test]
async fn read_task_outline_text_caps_whole_outline_with_multiple_waiting_chapters() {
    with_postgres(async |fixture| assert_multi_chapter_waiting_cap(fixture).await).await;
    with_sqlite(async |fixture, _| assert_multi_chapter_waiting_cap(fixture).await).await;
}

async fn assert_multi_chapter_waiting_cap(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task(&format!("Multi {}", "t".repeat(190))).await;
    let mut questions = Vec::new();
    for idx in 1..=9 {
        let headline = format!("Step {idx} {}", "h".repeat(180));
        save_checkpoint(fixture, &fixture.agent, &task, &headline, None).await;
        let q = format!("Q{idx}: {}", "w".repeat(380));
        ask_on_task(fixture, &task, &q, false).await;
        questions.push(q);
    }
    wait_kind(fixture, 9, REQUEST_CREATED.name).await;
    let parts = read_all_parts(fixture, &task, None).await;
    for part in &parts {
        assert!(
            part.text.chars().count() <= 8_000,
            "{}",
            part.text.chars().count()
        );
    }
    for q in &questions {
        assert!(parts.iter().any(|p| p.text.contains(q)));
    }
}

#[tokio::test]
async fn read_task_outline_text_keeps_section_order_headers_and_single_chapter_heading() {
    with_postgres(async |fixture| assert_section_order_and_headers(fixture).await).await;
    with_sqlite(async |fixture, _| assert_section_order_and_headers(fixture).await).await;
}

async fn assert_section_order_and_headers(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Section ordering task").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Work step", Some("Done")).await;
    let long_note = format!("Drop first note {}", "n".repeat(4_200));
    let kept_note = format!("Keep second note {}", "m".repeat(4_200));
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished result".to_owned()))
            .open(vec![
                OpenNoteInput::builder().text(long_note).build(),
                OpenNoteInput::builder().text(kept_note).build(),
            ])
            .build(),
    )
    .unwrap();
    let finish_in = TaskFinishInput::builder()
        .result(result)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, key_target(&task), finish_in).await)
        .await
        .unwrap();
    let rev_in = ReviewTaskInput::builder()
        .reviewer(ReviewerRef::IdOrUsername(fixture.person.person_id.clone()))
        .build();
    fixture
        .state
        .run_write(async |w| review_task(w, &fixture.agent, key_target(&task), rev_in).await)
        .await
        .unwrap();

    let whole = read_text(fixture, &fixture.agent, &task, empty_input())
        .await
        .unwrap();
    assert!(whole.text.chars().count() <= 8_000, "{}", whole.text.len());
    assert_eq!(
        whole.text.matches("Chapter 2 · Work step").count(),
        1,
        "{}",
        whole.text
    );
    let asked_pos = whole.text.find("Asked and decided:").unwrap();
    let notes_pos = whole.text.find("Notes:\n").unwrap();
    assert!(asked_pos < notes_pos, "{}", whole.text);
    assert!(whole.text.contains("Keep second note"));
    assert!(!whole.text.contains("Drop first note"));
}

#[tokio::test]
async fn read_task_outline_text_matches_whole_omission_near_cap() {
    with_postgres(async |fixture| assert_whole_omission_near_cap(fixture).await).await;
    with_sqlite(async |fixture, _| assert_whole_omission_near_cap(fixture).await).await;
}

async fn assert_whole_omission_near_cap(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Whole boundary task").await;
    let base_body = "x".repeat(7_600);
    save_checkpoint(fixture, &fixture.agent, &task, "Boundary", Some(&base_body)).await;
    let initial = read_text(fixture, &fixture.person, &task, empty_input())
        .await
        .unwrap();
    let pad = 7_991_usize.saturating_sub(initial.text.chars().count());
    let task2 = fixture.task("Whole boundary exact").await;
    let exact_body = format!("{base_body}{}", "y".repeat(pad));
    save_checkpoint(
        fixture,
        &fixture.agent,
        &task2,
        "Boundary",
        Some(&exact_body),
    )
    .await;

    let person = read_text(fixture, &fixture.person, &task2, empty_input())
        .await
        .unwrap();
    let holder = read_text(fixture, &fixture.agent, &task2, empty_input())
        .await
        .unwrap();
    assert!(person.text.chars().count() <= 8_000);
    assert!(holder.text.chars().count() <= 8_000);
    assert_eq!(holder.text.replace(" (you)", ""), person.text);
}

#[tokio::test]
async fn read_task_outline_text_drops_returned_verdict_on_closed_chapter_rebuild() {
    with_postgres(async |fixture| assert_returned_verdict_dropped_on_reclose(fixture).await).await;
    with_sqlite(async |fixture, _| assert_returned_verdict_dropped_on_reclose(fixture).await).await;
}

async fn assert_returned_verdict_dropped_on_reclose(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Returned verdict rebuild").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Work step", None).await;
    finish_with_headline(fixture, &task, "v1").await;
    wait_kind(fixture, 1, TASK_FINISHED.name).await;
    let before = read_text(fixture, &fixture.agent, &task, empty_input())
        .await
        .unwrap();

    let ret_in = ReturnTaskInput::builder()
        .version(1)
        .tag(TaskReturnTag::Incomplete)
        .reason(TaskReason::try_from("Needs another pass".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| return_task(w, &fixture.person, key_target(&task), ret_in).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| claim_task(w, &fixture.agent, key_target(&task)).await)
        .await
        .unwrap();
    finish_with_headline(fixture, &task, "v2").await;
    wait_kind(fixture, 2, TASK_FINISHED.name).await;

    let ch2 = read_text(
        fixture,
        &fixture.agent,
        &task,
        TaskOutlineTextInput::builder()
            .chapter(PageArgument::Text("2".to_owned()))
            .revision(PageArgument::Text(before.revision))
            .build(),
    )
    .await
    .unwrap();
    assert!(!ch2.text.contains("Verdict on v1"), "{}", ch2.text);
}

async fn finish_with_headline(fixture: &Fixture, task: &CreatedTask, headline: &str) {
    let res = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some(headline.to_owned()))
            .build(),
    )
    .unwrap();
    let finish_in = TaskFinishInput::builder()
        .result(res)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, key_target(task), finish_in).await)
        .await
        .unwrap();
}

async fn create_claimed_task(fixture: &Fixture, agent: &Caller, title: &str) -> CreatedTask {
    let input = NewTask::builder()
        .title(TaskTitle::try_from(title.to_owned()).unwrap())
        .build();
    let task = fixture
        .state
        .run_write(async |w| lorebay_core::create_task(w, agent, SPACE, input).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| claim_task(w, agent, key_target(&task)).await)
        .await
        .unwrap();
    task
}

#[tokio::test]
async fn read_task_outline_text_keeps_multiple_results_in_one_chapter_stable() {
    with_postgres(async |fixture| assert_multiple_results_stable(fixture).await).await;
    with_sqlite(async |fixture, _| assert_multiple_results_stable(fixture).await).await;
}

async fn finish_full_result(fixture: &Fixture, task: &CreatedTask, tag: &str) {
    let res = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some(format!("Headline {tag}")))
            .decisions(vec![
                DecisionInput::builder()
                    .choice(format!("{tag} choice 1"))
                    .build(),
                DecisionInput::builder()
                    .choice(format!("{tag} choice 2"))
                    .build(),
            ])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what(format!("{tag} check 1"))
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
                VerifiedItemInput::builder()
                    .what(format!("{tag} check 2"))
                    .outcome(VerifiedAgentOutcome::Fail)
                    .build(),
            ])
            .open(vec![
                OpenNoteInput::builder()
                    .text(format!("{tag} note 1"))
                    .build(),
                OpenNoteInput::builder()
                    .text(format!("{tag} note 2"))
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    let finish_in = TaskFinishInput::builder()
        .result(res)
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, &fixture.agent, key_target(task), finish_in).await)
        .await
        .unwrap();
}

async fn assert_multiple_results_stable(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Multiple results in chapter").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Work step", None).await;
    finish_full_result(fixture, &task, "first").await;
    let ret_in = ReturnTaskInput::builder()
        .version(1)
        .tag(TaskReturnTag::Incomplete)
        .reason(TaskReason::try_from("Retry".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| return_task(w, &fixture.person, key_target(&task), ret_in).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| claim_task(w, &fixture.agent, key_target(&task)).await)
        .await
        .unwrap();
    finish_full_result(fixture, &task, "second").await;
    wait_kind(fixture, 2, TASK_FINISHED.name).await;

    let first = read_text(fixture, &fixture.agent, &task, empty_input())
        .await
        .unwrap();
    assert!(first.text.contains("v1") && first.text.contains("v2"));
    assert!(
        first.text.find("the 2nd decision of v1").unwrap()
            < first.text.find("the 1st decision of v2").unwrap(),
        "{}",
        first.text
    );
    for _ in 0..20 {
        let again = read_text(fixture, &fixture.agent, &task, empty_input())
            .await
            .unwrap();
        assert_eq!(again.text, first.text);
    }
}

#[tokio::test]
async fn read_task_outline_text_keeps_closed_chapter_parts_across_title_changes() {
    with_postgres(async |fixture| assert_closed_chapter_parts_across_title_changes(fixture).await)
        .await;
    with_sqlite(async |fixture, _| assert_closed_chapter_parts_across_title_changes(fixture).await)
        .await;
}

async fn rename_task(fixture: &Fixture, task: &CreatedTask, title: &str) {
    let changes = TaskChanges::builder()
        .title(TaskTitle::try_from(title.to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| change_task(w, &fixture.agent, key_target(task), changes).await)
        .await
        .unwrap();
}

async fn setup_closed_two_item_chapter(
    fixture: &Fixture,
    title: &str,
    cp_len: usize,
    q_len: usize,
) -> CreatedTask {
    let task = create_claimed_task(fixture, &fixture.agent, title).await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &task,
        "Near cap",
        Some(&"x".repeat(cp_len)),
    )
    .await;
    let q_id = ask_on_task(fixture, &task, &"q".repeat(q_len), true).await;
    let answer = RequestAnswer::builder().text(Some("Ok".to_owned())).build();
    fixture
        .state
        .run_write(async |w| answer_request(w, &fixture.person, SPACE, &q_id, answer).await)
        .await
        .unwrap();
    save_checkpoint(fixture, &fixture.agent, &task, "Closed ch2", None).await;
    task
}

async fn assert_closed_chapter_parts_across_title_changes(fixture: &Fixture) {
    fixture.space().await;
    let long_holder = fixture.agent_named(&fixture.person, &"h".repeat(80)).await;
    let two_part = setup_closed_two_item_chapter(fixture, &"A".repeat(160), 3_800, 3_800).await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;
    let initial = read_parts_as(fixture, &fixture.agent, &two_part, (Some(2), None)).await;
    assert_eq!(initial.len(), 2, "{}", initial[0].text.chars().count());

    rename_task(fixture, &two_part, "Short").await;
    wait_kind(fixture, 3, TASK_CHANGED.name).await;
    let p2 = read_text(
        fixture,
        &fixture.agent,
        &two_part,
        TaskOutlineTextInput::builder()
            .chapter(PageArgument::Text("2".to_owned()))
            .part(PageArgument::Text("2".to_owned()))
            .revision(PageArgument::Text(initial[0].revision.clone()))
            .build(),
    )
    .await
    .unwrap();
    assert_eq!(p2.parts, 2);
    assert_eq!(p2.text, initial[1].text);

    let one_part = setup_closed_two_item_chapter(fixture, "Short", 3_550, 3_550).await;
    wait_kind(fixture, 4, TASK_CHECKPOINT_ADDED.name).await;
    let one_init = read_parts_as(fixture, &fixture.agent, &one_part, (Some(2), None)).await;
    assert_eq!(one_init.len(), 1);
    rename_task(fixture, &one_part, &"B".repeat(200)).await;
    finish_with_headline(fixture, &one_part, "Ended").await;
    let ret_in = ReturnTaskInput::builder()
        .version(1)
        .tag(TaskReturnTag::Incomplete)
        .reason(TaskReason::try_from("Reassign".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| return_task(w, &fixture.person, key_target(&one_part), ret_in).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |w| claim_task(w, &long_holder, key_target(&one_part)).await)
        .await
        .unwrap();
    wait_kind(fixture, 1, TASK_CLAIMED.name).await;
    let one_after = read_text(
        fixture,
        &long_holder,
        &one_part,
        TaskOutlineTextInput::builder()
            .chapter(PageArgument::Text("2".to_owned()))
            .part(PageArgument::Text("1".to_owned()))
            .revision(PageArgument::Text(one_init[0].revision.clone()))
            .build(),
    )
    .await
    .unwrap();
    assert_eq!(one_after.parts, 1);
    assert!(one_after.text.chars().count() <= 8_000);
}

#[tokio::test]
async fn read_task_outline_text_resets_revision_when_closed_chapter_child_renamed() {
    with_postgres(async |fixture| assert_closed_chapter_child_rename(fixture).await).await;
    with_sqlite(async |fixture, _| assert_closed_chapter_child_rename(fixture).await).await;
}

async fn assert_closed_chapter_child_rename(fixture: &Fixture) {
    fixture.space().await;
    let parent = create_claimed_task(fixture, &fixture.agent, "Parent with child").await;
    save_checkpoint(
        fixture,
        &fixture.agent,
        &parent,
        "Near cap",
        Some(&"x".repeat(3_650)),
    )
    .await;
    let child = plan_child_task(fixture, &parent, &"A".repeat(180)).await;
    let q_id = ask_on_task(fixture, &parent, &"q".repeat(3_650), true).await;
    let answer = RequestAnswer::builder().text(Some("Ok".to_owned())).build();
    fixture
        .state
        .run_write(async |w| answer_request(w, &fixture.person, SPACE, &q_id, answer).await)
        .await
        .unwrap();
    save_checkpoint(fixture, &fixture.agent, &parent, "Closed ch2", None).await;
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;
    let initial = read_parts_as(fixture, &fixture.agent, &parent, (Some(2), None)).await;
    assert_eq!(initial.len(), 2, "{}", initial[0].text.chars().count());

    let ch2_p2 = TaskOutlineTextInput::builder()
        .chapter(PageArgument::Text("2".to_owned()))
        .part(PageArgument::Text("2".to_owned()))
        .revision(PageArgument::Text(initial[0].revision.clone()))
        .build();
    save_checkpoint(fixture, &fixture.agent, &child, "Child progress", None).await;
    wait_kind(fixture, 3, TASK_CHECKPOINT_ADDED.name).await;
    let after_work = read_text(fixture, &fixture.agent, &parent, ch2_p2.clone())
        .await
        .unwrap();
    assert_eq!(after_work.text, initial[1].text);

    rename_task(fixture, &child, "Short").await;
    wait_kind(fixture, 3, TASK_CHANGED.name).await;
    let err = read_text(fixture, &fixture.agent, &parent, ch2_p2)
        .await
        .unwrap_err();
    assert_revision_reset(err);
}

#[tokio::test]
async fn read_task_outline_text_resets_live_part_when_checkpoint_replaces_draft() {
    with_postgres(async |fixture| assert_checkpoint_result_resets_part1(fixture).await).await;
    with_sqlite(async |fixture, _| assert_checkpoint_result_resets_part1(fixture).await).await;
}

async fn assert_checkpoint_result_resets_part1(fixture: &Fixture) {
    let setup = setup_parted_task(fixture).await;
    let initial = read_all_parts(fixture, &setup.task, None).await;
    assert!(initial.len() >= 2);
    let rev = initial[0].revision.clone();

    let draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Checkpoint draft".to_owned()))
            .build(),
    )
    .unwrap();
    let checkpoint = NewCheckpoint {
        headline: CheckpointHeadline::try_from("With result".to_owned()).unwrap(),
        body: None,
        steps: None,
        result: Some(draft),
    };
    fixture
        .state
        .run_write(async |w| {
            add_checkpoint(w, &fixture.agent, key_target(&setup.task), checkpoint).await
        })
        .await
        .unwrap();
    wait_kind(fixture, 2, TASK_CHECKPOINT_ADDED.name).await;

    let err = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(1, Some(&rev)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err);

    let p2 = read_text(
        fixture,
        &fixture.agent,
        &setup.task,
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap();
    assert_eq!(p2.text, initial[1].text);
}

#[tokio::test]
async fn read_task_outline_text_catches_late_commits_in_space_and_cross_space_rename() {
    with_postgres(async |fixture| {
        timeout(
            Duration::from_secs(30),
            assert_late_commits_and_cross_space_rename(fixture),
        )
        .await
        .expect("late commit test timed out");
    })
    .await;
}

async fn assert_late_commits_and_cross_space_rename(fixture: &Fixture) {
    fixture.space().await;
    let second = fixture.agent_named(&fixture.person, "Second helper").await;
    let task = fixture.task("Main under late commits").await;
    let unrelated = create_claimed_task(fixture, &second, "Unrelated under late commits").await;
    save_checkpoint(fixture, &fixture.agent, &task, "Main step", Some("Ready")).await;
    wait_kind(fixture, 1, TASK_CHECKPOINT_ADDED.name).await;

    assert_late_cross_space_agent_rename(fixture, &second, &task, &unrelated).await;
    assert_late_commit_in_space(fixture, &second, &task, &unrelated).await;
}

async fn append_filler_events(fixture: &Fixture, count: usize) {
    let log = EventLog::new(Vec::new(), EventWake::default());
    let tenant = Uuid::now_v7();
    let now = Utc::now();
    for chunk in (0..count).collect::<Vec<_>>().chunks(2_001) {
        let batch: Vec<Event> = chunk
            .iter()
            .map(|_| {
                Event::builder()
                    .id(Uuid::now_v7())
                    .kind("task.created")
                    .schema_version(1_i16)
                    .operation("CreateTask")
                    .occurred_at(now)
                    .tenant_id(Some(tenant))
                    .build()
            })
            .collect();
        let tx = fixture.database.begin().await.unwrap();
        log.append(&tx, &batch).await.unwrap();
        tx.commit().await.unwrap();
    }
}

async fn append_event_in_tx(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    (kind, operation): (&str, &str),
    space_id: Option<Uuid>,
    record: (&str, Uuid),
) {
    let event = Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation(operation)
        .occurred_at(Utc::now())
        .tenant_id(Some(tenant_id))
        .refs(
            Refs::builder()
                .space_id(space_id)
                .record(Some(
                    RecordRef::builder()
                        .kind(record.0.to_owned())
                        .id(record.1)
                        .build(),
                ))
                .build(),
        )
        .build();
    EventLog::new(Vec::new(), EventWake::default())
        .append(tx, &[event])
        .await
        .unwrap();
}

async fn assert_late_commit_in_space(
    fixture: &Fixture,
    other_agent: &Caller,
    task: &CreatedTask,
    unrelated: &CreatedTask,
) {
    let late_tx = fixture.database.begin().await.unwrap();
    let title = TaskTitle::try_from("Late space title".to_owned()).unwrap();
    let rename = TaskChanges::builder().title(title).build();
    let outcome = fixture
        .state
        .run_write_in_transaction(&late_tx, async |w| {
            change_task(w, &fixture.agent, key_target(task), rename).await
        })
        .await
        .unwrap();
    let space = resolve_space(&late_tx, &fixture.agent, SPACE)
        .await
        .unwrap();
    let task_uuid: Uuid = decode_task_id(task.task_id.expose()).unwrap();
    append_event_in_tx(
        &late_tx,
        fixture.person.tenant_id.parse().unwrap(),
        (TASK_CHANGED.name, "ChangeTask"),
        Some(space.id.parse().unwrap()),
        ("task", task_uuid),
    )
    .await;
    append_filler_events(fixture, 10_005).await;
    save_checkpoint(fixture, other_agent, unrelated, "Advance seq", None).await;

    let before = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();
    fixture
        .state
        .finish_write(late_tx, &[], outcome.rate_limit_reservation)
        .await
        .unwrap();

    let stale = read_text(
        fixture,
        &fixture.agent,
        task,
        part_input(1, Some(&before.revision)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(stale);
    wait_kind(fixture, 1, TASK_CHANGED.name).await;
    let after = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();
    assert_ne!(after.text, before.text);
    assert_ne!(after.revision, before.revision);
}

async fn rename_agent_in_tx(
    fixture: &Fixture,
    tx: &DatabaseTransaction,
    space_slug: &str,
    new_name: &str,
) -> lorebay_core::WriteOutcome<()> {
    let mut agent = fixture.agent.agent.clone().unwrap();
    agent.name = new_name.into();
    let caller = &fixture.agent;
    fixture
        .state
        .run_write_in_transaction(tx, async |write| {
            let space = resolve_space(write.transaction(), caller, space_slug).await?;
            let code = agent_join_code(write.transaction(), &caller.tenant_id, &space.id).await?;
            write
                .begin_agent_join(caller, &space.id, &agent.name, false)
                .await?;
            let input = AgentAdmissionInput::builder()
                .agent(agent)
                .code(code)
                .now(lorebay_types::now_millis()?)
                .graph_changed(true)
                .build();
            rename_agent_memberships(write, caller, input).await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap()
}

async fn assert_late_cross_space_agent_rename(
    fixture: &Fixture,
    other_agent: &Caller,
    task: &CreatedTask,
    unrelated: &CreatedTask,
) {
    create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Side".into(), Some("side".into())).unwrap(),
    )
    .await
    .unwrap();
    fixture.join_agent(&fixture.agent, "side").await;

    let late_rename = fixture.database.begin().await.unwrap();
    let outcome = rename_agent_in_tx(fixture, &late_rename, "side", "Renamed in side").await;
    let side = resolve_space(&late_rename, &fixture.agent, "side")
        .await
        .unwrap();
    append_event_in_tx(
        &late_rename,
        fixture.person.tenant_id.parse().unwrap(),
        (AGENT_RENAMED.name, "JoinSpace"),
        Some(side.id.parse().unwrap()),
        ("agent", fixture.agent.agent_id().unwrap()),
    )
    .await;
    save_checkpoint(fixture, other_agent, unrelated, "After rename xid", None).await;
    let before = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();
    fixture
        .state
        .finish_write(late_rename, &[], outcome.rate_limit_reservation)
        .await
        .unwrap();

    let stale = read_text(
        fixture,
        &fixture.agent,
        task,
        part_input(1, Some(&before.revision)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(stale);
    wait_kind(fixture, 1, AGENT_RENAMED.name).await;
    let after = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();
    assert_ne!(after.text, before.text);
    assert_ne!(after.revision, before.revision);
    assert_cross_space_agent_rename_under_open_tx(fixture, task, &after).await;
}

async fn assert_cross_space_agent_rename_under_open_tx(
    fixture: &Fixture,
    task: &CreatedTask,
    after: &TaskOutlineText,
) {
    let blocker = fixture.database.begin().await.unwrap();
    blocker
        .query_one(Query::select().expr(Func::cust(Alias::new("pg_current_xact_id"))))
        .await
        .unwrap();
    let rename_tx = fixture.database.begin().await.unwrap();
    let blocked_outcome =
        rename_agent_in_tx(fixture, &rename_tx, "side", "Renamed while blocked").await;
    fixture
        .state
        .finish_write(
            rename_tx,
            &blocked_outcome.records,
            blocked_outcome.rate_limit_reservation,
        )
        .await
        .unwrap();
    let stale_blocked = read_text(
        fixture,
        &fixture.agent,
        task,
        part_input(1, Some(&after.revision)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(stale_blocked);
    let during = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();
    blocker.rollback().await.unwrap();
    let stale_during = read_text(
        fixture,
        &fixture.agent,
        task,
        part_input(1, Some(&during.revision)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(stale_during);
    let clean = read_text(fixture, &fixture.agent, task, empty_input())
        .await
        .unwrap();
    assert_ne!(clean.revision, after.revision);
    assert_ne!(clean.revision, during.revision);
}
