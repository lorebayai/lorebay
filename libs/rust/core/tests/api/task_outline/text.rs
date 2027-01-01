use std::collections::HashMap;
use std::sync::Arc;

use chrono::DateTime;
use futures_util::future::BoxFuture;
use lorebay_core::{
    AddressSuggestionInput, AskQuestion, Caller, CheckpointBody, CheckpointHeadline, CreatedTask,
    FILE_UPLOADED, LibraryState, MEMBER_ADDED, NewCheckpoint, NewKnowledgeEntry, OfferTask,
    PageArgument, PersonRequestContent, PersonRequestSource, PersonRequestTarget, PersonTimeZones,
    REQUEST_CREATED, REQUEST_RESOLVED, REQUEST_WITHDRAWN, RequestAnswer, SUGGESTION_SENT,
    SUGGESTIONS_SURFACE, SuggestTaskInput, SuggestionAnchorInput, SuggestionTarget, TASK_CHANGED,
    TASK_CHECKPOINT_ADDED, TASK_UNCLAIMED, TaskChanges, TaskError, TaskOutlineChapterState,
    TaskOutlineText, TaskOutlineTextInput, TaskResultDraft, TaskResultInput, TaskTarget, TaskTitle,
    VerifiedAgentOutcome, VerifiedItemInput, add_checkpoint, address_suggestion, answer_request,
    approve_person_request, ask_question, change_task, deliver_ordinary_arrivals, offer_task,
    read_person_request_by_proposal_id, read_task_outline_text, record_agent_call,
    submit_person_request, suggest_task, withdraw_person_request,
};
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::super::helpers::{TestCallerResolver, finish_registration, org_member, register};

use super::{
    FixedClock, Fixture, Gates, SPACE, new_task, wait_for_events, with_postgres, with_sqlite,
};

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
        used: Vec::new(),
        spend: None,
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
    ask_as(
        (&fixture.state, &fixture.person),
        &fixture.agent,
        task,
        question,
        blocking,
    )
    .await
}

async fn ask_as(
    (state, sponsor): (&LibraryState, &Caller),
    agent: &Caller,
    task: &CreatedTask,
    question: &str,
    blocking: bool,
) -> String {
    let input: AskQuestion = serde_json::from_value(serde_json::json!({
        "to": sponsor.person_id,
        "question": question,
        "task_id": task.task_id.expose(),
        "wait": blocking
    }))
    .unwrap();
    let asked = state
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
    read_parts_as(&fixture.state, &fixture.agent, task, (None, rev)).await
}

async fn read_parts_as(
    state: &LibraryState,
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
    let first = read_task_outline_text(state, caller, key_target(task), input(1, rev))
        .await
        .unwrap();
    let mut parts = vec![first.clone()];
    for part_num in 2..=first.parts {
        let next = read_task_outline_text(
            state,
            caller,
            key_target(task),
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

struct Kolkata;

impl PersonTimeZones for Kolkata {
    fn time_zones<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: Uuid,
        people: &'a [Uuid],
    ) -> BoxFuture<'a, anyhow::Result<HashMap<Uuid, String>>> {
        Box::pin(async {
            Ok(people
                .iter()
                .map(|&id| (id, "Asia/Kolkata".into()))
                .collect())
        })
    }
}

#[tokio::test]
async fn read_task_outline_text_keeps_the_answer_clock_and_offset_together() {
    with_postgres(check_answer_clock).await;
    with_sqlite(async |fixture, _| check_answer_clock(fixture).await).await;
}

async fn check_answer_clock(fixture: &Fixture) {
    fixture.space().await;
    let instant = DateTime::parse_from_rfc3339("2026-12-04T07:00:00Z").unwrap();
    let state = fixture.state_with(Gates {
        clock: Some(Arc::new(FixedClock(instant.into()))),
        person_time_zones: Some(Arc::new(Kolkata)),
        ..Gates::default()
    });
    let task = new_task(&state, &fixture.agent, "Paged answer").await;
    let question = ask_as(
        (&state, &fixture.person),
        &fixture.agent,
        &task,
        "Ready?",
        false,
    )
    .await;
    let answer = RequestAnswer::builder()
        .text(Some("A".repeat(7_558)))
        .build();
    state
        .run_write(async |write| {
            answer_request(write, &fixture.person, SPACE, &question, answer).await
        })
        .await
        .unwrap();
    wait_kind(fixture, 1, REQUEST_RESOLVED.name).await;

    let parts = read_parts_as(&state, &fixture.agent, &task, (Some(1), None)).await;
    assert!(parts.len() > 1);
    let last = &parts.last().unwrap().text;
    assert!(last.contains("12:30 PM GMT+5:30"), "{last}");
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
async fn read_task_outline_text_shows_picked_up_and_waiting_suggestions() {
    with_postgres(assert_task_outline_suggestions).await;
    with_sqlite(async |fixture, _| assert_task_outline_suggestions(fixture).await).await;
}

async fn send_suggestion(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    words: &str,
    on: Vec<SuggestionAnchorInput>,
) -> String {
    state
        .run_write(async |write| {
            suggest_task(
                write,
                caller,
                key_target(task),
                SuggestTaskInput::builder().words(words).on(on).build(),
            )
            .await
        })
        .await
        .unwrap()
        .id
}

async fn seed_task_outline_suggestions(fixture: &Fixture, state: &LibraryState) -> CreatedTask {
    record_agent_call(state, &fixture.agent).await.unwrap();
    let task = new_task(state, &fixture.agent, "Task with suggestions").await;
    let anchor = SuggestionAnchorInput::builder()
        .record(task.key.clone())
        .revision(Some(1))
        .build();
    let s1_id = send_suggestion(
        state,
        &fixture.person,
        &task,
        "Try one region first",
        vec![anchor],
    )
    .await;
    deliver_ordinary_arrivals(state, &fixture.agent)
        .await
        .unwrap();
    let cp = NewCheckpoint {
        used: Vec::new(),
        spend: None,
        headline: CheckpointHeadline::try_from("Started region rollout".to_owned()).unwrap(),
        body: None,
        steps: None,
        result: None,
    };
    let saved = state
        .run_write(async |write| add_checkpoint(write, &fixture.agent, key_target(&task), cp).await)
        .await
        .unwrap();
    state
        .run_write(async |write| {
            address_suggestion(
                write,
                &fixture.agent,
                SuggestionTarget::builder()
                    .path_space(Some(SPACE))
                    .suggestion_id(s1_id.as_str())
                    .build(),
                AddressSuggestionInput::builder()
                    .by(saved.checkpoint.id)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    send_suggestion(
        state,
        &fixture.person,
        &task,
        "Keep the retry budget small",
        Vec::new(),
    )
    .await;
    task
}

async fn assert_task_outline_suggestions(fixture: &Fixture) {
    fixture.space().await;
    let state = fixture.state_with(Gates {
        surfaces: vec![SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    let task = seed_task_outline_suggestions(fixture, &state).await;
    let whole = read_task_outline_text(&state, &fixture.agent, key_target(&task), empty_input())
        .await
        .unwrap();
    for needle in [
        "Suggestion S-1 picked up from alice: Try one region first",
        "T-1 · selected at rev 1",
        "Suggestion S-2 from alice, waiting for ",
        "Keep the retry budget small",
    ] {
        assert!(
            whole.text.contains(needle),
            "missing {needle}: {}",
            whole.text
        );
    }
    assert!(
        !whole.text.contains("Suggestion S-1 from alice, waiting"),
        "{}",
        whole.text
    );

    let ch1 = read_task_outline_text(
        &state,
        &fixture.agent,
        key_target(&task),
        TaskOutlineTextInput::builder()
            .chapter(PageArgument::Text("1".to_owned()))
            .build(),
    )
    .await
    .unwrap();
    assert!(
        ch1.text
            .contains("Suggestion S-1 picked up from alice: Try one region first"),
        "{}",
        ch1.text
    );
    assert!(
        !ch1.text.contains("Keep the retry budget small"),
        "{}",
        ch1.text
    );
}

#[tokio::test]
async fn read_task_outline_text_keeps_waiting_suggestions_whole_in_parts() {
    with_postgres(assert_parted_suggestions).await;
    with_sqlite(async |fixture, _| assert_parted_suggestions(fixture).await).await;
}

async fn assert_parted_suggestions(fixture: &Fixture) {
    fixture.space().await;
    let state = fixture.state_with(Gates {
        surfaces: vec![SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    let task = new_task(&state, &fixture.agent, "Parted suggestions").await;
    let mut bodies = Vec::new();
    for idx in 1..=4 {
        let body = format!(
            "S{idx}: {}",
            char::from(b'a' + u8::try_from(idx).unwrap())
                .to_string()
                .repeat(1_990)
        );
        send_suggestion(&state, &fixture.person, &task, &body, Vec::new()).await;
        bodies.push(body);
    }

    wait_kind(fixture, 4, SUGGESTION_SENT.name).await;
    let parts = read_parts_as(&state, &fixture.agent, &task, (None, None)).await;
    assert!(parts.len() >= 2);
    for body in &bodies {
        assert!(
            parts.iter().any(|part| part.text.contains(body)),
            "suggestion was split or omitted"
        );
    }
    let rev = parts[0].revision.clone();
    send_suggestion(
        &state,
        &fixture.person,
        &task,
        "New suggestion invalidates parts",
        Vec::new(),
    )
    .await;
    wait_kind(fixture, 5, SUGGESTION_SENT.name).await;

    let err = read_task_outline_text(
        &state,
        &fixture.agent,
        key_target(&task),
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err);

    assert_anchored_file_upload_resets_suggestion_parts(fixture, &state, &task).await;
    assert_unclaim_resets_suggestion_parts(fixture, &state, &task).await;
}

async fn assert_anchored_file_upload_resets_suggestion_parts(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
) {
    let file_v1 = finish_registration(
        fixture,
        task,
        register(&fixture.state, &fixture.streams, &fixture.agent, task).await,
    )
    .await;
    wait_kind(fixture, 1, FILE_UPLOADED.name).await;
    send_suggestion(
        state,
        &fixture.person,
        task,
        "Check the attached file before uploading again",
        vec![
            SuggestionAnchorInput::builder()
                .record(file_v1.key)
                .revision(Some(1))
                .build(),
        ],
    )
    .await;
    wait_kind(fixture, 6, SUGGESTION_SENT.name).await;
    let rev = read_parts_as(state, &fixture.agent, task, (None, None)).await[0]
        .revision
        .clone();
    let _file_v2 = finish_registration(
        fixture,
        task,
        register(&fixture.state, &fixture.streams, &fixture.agent, task).await,
    )
    .await;
    wait_kind(fixture, 2, FILE_UPLOADED.name).await;

    let err = read_task_outline_text(
        state,
        &fixture.agent,
        key_target(task),
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err);
}

async fn assert_unclaim_resets_suggestion_parts(
    fixture: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
) {
    let resolver = TestCallerResolver::default();
    let (_, sam_id) = org_member(state, &resolver, &fixture.person, "sam", &[SPACE]).await;
    wait_kind(fixture, 1, MEMBER_ADDED.name).await;
    let rev = read_parts_as(state, &fixture.agent, task, (None, None)).await[0]
        .revision
        .clone();
    state
        .run_write(async |write| {
            offer_task(
                write,
                &fixture.agent,
                SPACE,
                OfferTask::builder()
                    .task_id(Secret::from(task.task_id.expose().to_owned()))
                    .to(sam_id)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    wait_kind(fixture, 1, TASK_UNCLAIMED.name).await;

    let err = read_task_outline_text(
        state,
        &fixture.agent,
        key_target(task),
        part_input(2, Some(&rev)),
    )
    .await
    .unwrap_err();
    assert_revision_reset(err);
}
