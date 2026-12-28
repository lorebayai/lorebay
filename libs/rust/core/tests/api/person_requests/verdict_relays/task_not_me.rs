use lorebay_core::{
    DeclineTaskInput, LeaveRecipients, LibraryState, NotMeTaskInput, NotMeTaskOutcome, OfferTask,
    PersonDetails, RemovalConfirmation, TaskDeclineReason, TaskReviewState, TaskState,
    change_person, claim_task, decline_task, leave_space, list_arrivals, not_me_task, offer_task,
    remove_agent,
};

use super::super::super::helpers::wait_for_events;
use super::*;

async fn take_back(
    state: &LibraryState,
    caller: &Caller,
    task: &str,
    decision: &str,
    preview: Option<Vec<String>>,
) -> Result<NotMeTaskOutcome, PersonRequestError> {
    let confirm = preview.as_ref().map(|_| true);
    let input = NotMeTaskInput::builder()
        .decision(decision)
        .confirm(confirm)
        .preview(preview)
        .build();
    state
        .run_write(async |write| not_me_task(write, caller, task_target(task), input).await)
        .await
}

async fn preview(state: &LibraryState, caller: &Caller, task: &str, decision: &str) -> Vec<String> {
    let error = take_back(state, caller, task, decision, None)
        .await
        .unwrap_err();
    assert!(
        matches!(error, PersonRequestError::ConfirmRequired { .. }),
        "expected take-back preview, got {error:?}"
    );
    let PersonRequestError::ConfirmRequired { preview, .. } = error else {
        return Vec::new();
    };
    preview.iter().map(Message::english).collect()
}

pub(super) async fn void_task_verdict(
    state: &LibraryState,
    caller: &Caller,
    task: &str,
    decision: &str,
) -> NotMeTaskOutcome {
    let offered = preview(state, caller, task, decision).await;
    take_back(state, caller, task, decision, Some(offered))
        .await
        .unwrap()
}

#[tokio::test]
async fn not_me_task_refuses_preview_after_intervening_acceptance() {
    with_sqlite(async |fixture, _| changed_preview(fixture).await).await;
    with_postgres(changed_preview).await;
}

async fn changed_preview(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let sam = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Review with another person", false).await;
    let id = delivered.read.task.task_id.expose();
    let accepted = relay_accept(&state, &sam, id, None).await;
    let returned = relay_return(
        &state,
        &relayer,
        id,
        accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    let decision = &returned.verdict.id;
    let offered = preview(&state, &fixture.person, id, decision).await;
    assert!(offered.iter().any(|line| line.ends_with("out of Returned")));
    let accept = AcceptTaskInput::builder()
        .version(1)
        .review_revision(returned.review_revision)
        .build();
    state
        .run_write(async |write| accept_task(write, &sam, task_target(id), accept).await)
        .await
        .unwrap();

    let refused = take_back(&state, &fixture.person, id, decision, Some(offered))
        .await
        .unwrap_err();
    assert!(
        matches!(refused, PersonRequestError::PreviewChanged { .. }),
        "{refused:?}"
    );
    let read = read_task(&state, &fixture.person, SPACE, id, None)
        .await
        .unwrap();
    assert_eq!(read.task.verdicts.len(), 3);
    assert!(read.task.verdicts[1].voided_by.is_none());
}

#[tokio::test]
async fn not_me_task_refuses_preview_when_remaining_verdict_changes() {
    with_sqlite(async |fixture, _| replaced_return(fixture).await).await;
    with_postgres(replaced_return).await;
}

async fn replaced_return(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let sam = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    let sam_agent = signed_reviewer(fixture, &sam, &maker).await;
    let delivered = finish_reviewed(&state, &maker, "Budget review", false).await;
    let id = delivered.read.task.task_id.expose();
    let (acceptance, second_return) =
        return_accept_return(&state, (&sam, &relayer, &sam_agent), id).await;
    let decision = &acceptance.verdict.id;
    let offered = preview(&state, &fixture.person, id, decision).await;
    void_task_verdict(&state, &sam, id, &second_return.verdict.id).await;

    let refusal = take_back(&state, &fixture.person, id, decision, Some(offered))
        .await
        .unwrap_err();
    assert!(
        matches!(refusal, PersonRequestError::PreviewChanged { .. }),
        "{refusal:?}"
    );
    let read = read_task(&state, &fixture.person, SPACE, id, None)
        .await
        .unwrap();
    assert_eq!(read.task.review, Some(TaskReviewState::Accepted));
    assert!(read.task.verdicts[1].voided_by.is_none());
}

async fn return_accept_return(
    state: &LibraryState,
    (reviewer, accept_agent, return_agent): (&Caller, &Caller, &Caller),
    id: &str,
) -> (TaskVerdictOutcome, TaskVerdictOutcome) {
    let first = relay_return(state, reviewer, id, 0, None).await;
    let accept = AcceptTaskInput::builder()
        .version(1)
        .review_revision(first.review_revision)
        .quote(Some(ACCEPT_WORDS.to_owned()))
        .build();
    let accepted = state
        .run_write(async |write| accept_task(write, accept_agent, task_target(id), accept).await)
        .await
        .unwrap();
    let send_back = ReturnTaskInput::builder()
        .version(1)
        .review_revision(accepted.review_revision)
        .reason(TaskReason::try_from("Check the revised totals.".to_owned()).unwrap())
        .quote(Some(RETURN_WORDS.to_owned()))
        .build();
    let returned = state
        .run_write(async |write| return_task(write, return_agent, task_target(id), send_back).await)
        .await
        .unwrap();
    (accepted, returned)
}

async fn signed_reviewer(fixture: &Fixture, reviewer: &Caller, maker: &Caller) -> Caller {
    Caller {
        agent_sign_in_id: maker.agent_sign_in_id.clone(),
        channel: Some(ActorChannel::Mcp),
        ..fixture.agent_named(reviewer, "Review agent").await
    }
}

#[tokio::test]
async fn not_me_task_restores_previous_verdict_and_leaves_returned() {
    with_sqlite(async |fixture, _| restores_verdict(fixture).await).await;
    with_postgres(restores_verdict).await;
}

async fn restores_verdict(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let sam = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    list_arrivals(&state, &maker, None).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Reviewed result", false).await;
    let id = delivered.read.task.task_id.expose();
    let accepted = relay_accept(&state, &sam, id, None).await;
    let returned = relay_return(
        &state,
        &relayer,
        id,
        accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    let receipt = void_task_verdict(&state, &fixture.person, id, &returned.verdict.id).await;

    assert_eq!(receipt.review, TaskReviewState::Accepted);
    assert_eq!(receipt.review_revision, accepted.review_revision);
    assert_eq!(receipt.verdicts[0].by.id, sam.person_id());
    assert_eq!(
        receipt.verdicts[1].voided_by.as_ref().unwrap().id,
        fixture.person.person_id()
    );
    let read = read_task(&state, &fixture.person, SPACE, id, None)
        .await
        .unwrap();
    assert_eq!(read.task.review, Some(TaskReviewState::Accepted));
    assert_notice(&state, &maker, &receipt.key, "request for changes on").await;
}

#[tokio::test]
async fn not_me_task_reopens_request_for_earlier_relayed_verdict() {
    with_sqlite(async |fixture, _| reopen_request(fixture, Reopened::Pending).await).await;
    with_postgres(async |fixture| reopen_request(fixture, Reopened::Pending).await).await;
}

#[tokio::test]
async fn not_me_task_keeps_earlier_reviewer_after_departure() {
    with_sqlite(async |fixture, _| reopen_after_reviewer_leaves(fixture).await).await;
    with_postgres(reopen_after_reviewer_leaves).await;
}

async fn reopen_after_reviewer_leaves(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let sam = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    let details = PersonDetails::new("sam".into(), "alice".into()).unwrap();
    state
        .run_write(async |write| {
            change_person(write, &sam.tenant_id, sam.person_id(), details).await
        })
        .await
        .unwrap();
    let sam_agent = signed_reviewer(fixture, &sam, &maker).await;
    let delivered = finish_reviewed(&state, &maker, "Review before Sam leaves", true).await;
    let id = delivered.read.task.task_id.expose();
    let request_id = review_request_id(&delivered);
    let accepted = relay_accept(&state, &sam_agent, id, Some(ACCEPT_WORDS)).await;
    let returned = relay_return(
        &state,
        &relayer,
        id,
        accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    void_decision(&state, &sam, request_id, &accepted.verdict.id).await;
    let decision = &returned.verdict.id;
    let offered = preview(&state, &fixture.person, id, decision).await;
    leave_space(
        &state,
        &sam,
        SPACE,
        &LeaveRecipients::default(),
        RemovalConfirmation::Confirmed,
    )
    .await
    .unwrap();

    take_back(&state, &fixture.person, id, decision, Some(offered))
        .await
        .unwrap();
    let row = read_person_request(&state, &fixture.person, SPACE, request_id)
        .await
        .unwrap();
    let row = serde_json::to_value(row).unwrap();
    assert_eq!(row["state"], "open");
    assert_eq!(row["waits_on"]["id"], sam.person_id());
}

#[tokio::test]
async fn not_me_task_stales_earlier_request_with_link_to_newer_version() {
    with_sqlite(async |fixture, _| reopen_request(fixture, Reopened::Stale).await).await;
    with_postgres(async |fixture| reopen_request(fixture, Reopened::Stale).await).await;
}

#[tokio::test]
async fn not_me_task_withdraws_request_when_delivering_agent_is_gone() {
    with_sqlite(async |fixture, _| reopen_request(fixture, Reopened::Withdrawn).await).await;
    with_postgres(async |fixture| reopen_request(fixture, Reopened::Withdrawn).await).await;
}

#[derive(Clone, Copy)]
enum Reopened {
    Pending,
    Stale,
    Withdrawn,
}

async fn reopen_request(fixture: &Fixture, expected: Reopened) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Result with a request", true).await;
    let id = delivered.read.task.task_id.expose();
    let request_id = review_request_id(&delivered);
    let accepted = relay_accept(&state, &relayer, id, Some(ACCEPT_WORDS)).await;
    let returned = relay_return(
        &state,
        &relayer,
        id,
        accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    let newer = before_reopen(&state, (&fixture.person, &maker), id, expected).await;
    void_decision(&state, &fixture.person, request_id, &accepted.verdict.id).await;
    let before = read_person_request(&state, &fixture.person, SPACE, request_id)
        .await
        .unwrap();
    assert_eq!(serde_json::to_value(before).unwrap()["state"], "resolved");
    let receipt = void_task_verdict(&state, &fixture.person, id, &returned.verdict.id).await;
    assert_eq!(receipt.version, 1);
    assert_eq!(receipt.review, TaskReviewState::Unreviewed);

    assert_reopened_request(fixture, &state, (id, request_id), (expected, newer)).await;
}

async fn before_reopen(
    state: &LibraryState,
    (person, maker): (&Caller, &Caller),
    id: &str,
    expected: Reopened,
) -> Option<TaskWrite> {
    match expected {
        Reopened::Pending => None,
        Reopened::Stale => {
            claim_next(state, maker, id).await;
            Some(
                state
                    .run_write(async |write| {
                        finish_task(
                            write,
                            maker,
                            task_target(id),
                            finish_input("New delivery", true),
                        )
                        .await
                    })
                    .await
                    .unwrap(),
            )
        }
        Reopened::Withdrawn => {
            remove_agent(state, person, SPACE, maker.agent().unwrap(), true)
                .await
                .unwrap();
            None
        }
    }
}

async fn assert_reopened_request(
    fixture: &Fixture,
    state: &LibraryState,
    (id, request_id): (&str, &str),
    (expected, newer): (Reopened, Option<TaskWrite>),
) {
    let row = read_person_request(state, &fixture.person, SPACE, request_id)
        .await
        .unwrap();
    let row = serde_json::to_value(row).unwrap();
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "task.verdict_voided"
    })
    .await
    .unwrap();
    let event = events
        .iter()
        .find(|event| event.kind == "task.verdict_voided")
        .unwrap();
    match expected {
        Reopened::Pending => {
            assert_eq!(row["state"], "open");
            assert_eq!(row["waits_on"]["id"], fixture.person.person_id());
        }
        Reopened::Stale => {
            assert_eq!(row["state"], "stale");
            assert_eq!(row["target"]["version"], 2);
            assert_eq!(row["words"]["version"], 1);
            let newer = newer.unwrap();
            let after = read_task(state, &fixture.person, SPACE, id, None)
                .await
                .unwrap();
            assert_eq!(after.task.result_version, 2);
            assert_eq!(
                after.task.review_request.unwrap().expect_full().id,
                review_request_id(&newer)
            );
            assert!(after.task.verdicts.is_empty());
        }
        Reopened::Withdrawn => {
            assert_eq!(row["state"], "withdrawn");
            assert_eq!(row["cause"], "not_me");
        }
    }
    assert_eq!(
        event
            .metadata
            .get("request")
            .and_then(serde_json::Value::as_str),
        (!matches!(expected, Reopened::Withdrawn)).then_some(request_id)
    );
}

#[tokio::test]
async fn not_me_task_keeps_claimed_attempt() {
    with_sqlite(async |fixture, _| keeps_attempt(fixture).await).await;
    with_postgres(keeps_attempt).await;
}

async fn keeps_attempt(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    list_arrivals(&state, &maker, None).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Next attempt", false).await;
    let id = delivered.read.task.task_id.expose();
    let returned = relay_return(&state, &relayer, id, 0, Some(RETURN_WORDS)).await;
    claim_next(&state, &relayer, id).await;
    let receipt = void_task_verdict(&state, &fixture.person, id, &returned.verdict.id).await;

    let read = read_task(&state, &fixture.person, SPACE, id, None)
        .await
        .unwrap();
    assert_eq!(read.task.state, TaskState::Working);
    assert_eq!(read.task.result_version, 1);
    assert_eq!(
        receipt.verdicts[0].voided_by.as_ref().unwrap().id,
        fixture.person.person_id()
    );
    assert_notice(&state, &maker, &receipt.key, "request for changes on").await;
}

async fn claim_next(state: &LibraryState, maker: &Caller, id: &str) {
    state
        .run_write(async |write| claim_task(write, maker, task_target(id)).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn not_me_task_notice_reaches_delivering_agent_while_task_is_offered() {
    with_sqlite(async |fixture, _| notice_while_offered(fixture).await).await;
    with_postgres(notice_while_offered).await;
}

async fn notice_while_offered(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let sam = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Contributor)
        .await
        .unwrap();
    list_arrivals(&state, &maker, None).await.unwrap();
    let delivered =
        finish_reviewed(&state, &maker, "Delivery with an offered follow-up", false).await;
    let id = delivered.read.task.task_id.expose();
    let returned = relay_return(&state, &relayer, id, 0, Some(RETURN_WORDS)).await;
    claim_next(&state, &relayer, id).await;
    let offer = OfferTask::builder()
        .task_id(delivered.read.task.task_id.clone())
        .to(sam.person_id())
        .build();
    state
        .run_write(async |write| offer_task(write, &relayer, SPACE, offer).await)
        .await
        .unwrap();

    let receipt = void_task_verdict(&state, &fixture.person, id, &returned.verdict.id).await;
    assert_notice(&state, &maker, &receipt.key, "request for changes on").await;
}

#[tokio::test]
async fn not_me_task_notice_survives_new_claimant() {
    with_sqlite(async |fixture, _| notice_after_claim(fixture).await).await;
    with_postgres(notice_after_claim).await;
}

async fn notice_after_claim(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let next = fixture
        .agent_named(&fixture.person, "Follow-up agent")
        .await;
    list_arrivals(&state, &maker, None).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Delivery with follow-up", false).await;
    let id = delivered.read.task.task_id.expose();
    let accepted = relay_accept(&state, &relayer, id, Some(ACCEPT_WORDS)).await;
    relay_return(
        &state,
        &relayer,
        id,
        accepted.review_revision,
        Some(RETURN_WORDS),
    )
    .await;
    let before = list_arrivals(&state, &maker, None).await.unwrap();
    let seen = &before.items.last().unwrap().id;
    void_task_verdict(&state, &fixture.person, id, &accepted.verdict.id).await;
    claim_next(&state, &next, id).await;
    read_task(&state, &maker, SPACE, id, None).await.unwrap();

    let after = list_arrivals(&state, &maker, Some(seen)).await.unwrap();
    assert!(
        after
            .items
            .iter()
            .any(|item| item.kind == "not_me" && item.task_id.as_deref() == Some(id)),
        "{after:?}"
    );
}

#[tokio::test]
async fn not_me_task_restores_delivery_without_obsolete_reviewer_warning() {
    with_sqlite(async |fixture, _| restores_delivery(fixture).await).await;
    with_postgres(restores_delivery).await;
}

async fn restores_delivery(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let delivered = finish_reviewed(
        &state,
        &maker,
        "Delivery before another reviewer joins",
        true,
    )
    .await;
    let id = delivered.read.task.task_id.expose();
    assert!(delivered.read.task.review_request.is_none());
    assert_eq!(
        delivered.read.task.review_words.as_deref(),
        Some("No reviewer yet")
    );
    let bob = person(fixture, "bob").await.unwrap();
    member(fixture, "bob", SpaceRole::Owner).await.unwrap();
    let bob_agent = signed_reviewer(fixture, &bob, &maker).await;
    let accepted = relay_accept(&state, &bob_agent, id, Some(ACCEPT_WORDS)).await;
    let receipt = void_task_verdict(&state, &bob, id, &accepted.verdict.id).await;

    assert!(
        receipt.review_words.starts_with("Delivered to "),
        "{receipt:?}"
    );
    let read = read_task(&state, &bob, SPACE, id, None).await.unwrap();
    assert_eq!(
        read.task.review_words.as_deref(),
        Some(receipt.review_words.as_str())
    );
    assert!(read.task.review_reason.is_none());
    assert!(read.task.review_request.is_none());
}

#[tokio::test]
async fn not_me_task_tells_delivering_agent_of_voided_decline() {
    with_sqlite(async |fixture, _| decline_notice(fixture).await).await;
    with_postgres(decline_notice).await;
}

async fn decline_notice(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    list_arrivals(&state, &maker, None).await.unwrap();
    let delivered = finish_reviewed(&state, &maker, "Declined result", false).await;
    let id = delivered.read.task.task_id.expose();
    let input = DeclineTaskInput::builder()
        .version(1)
        .reason(TaskDeclineReason::NotNeeded)
        .quote(Some("Decline this result.".to_owned()))
        .build();
    let decline = state
        .run_write(async |write| decline_task(write, &relayer, task_target(id), input).await)
        .await
        .unwrap();
    let receipt = void_task_verdict(&state, &fixture.person, id, &decline.verdict.id).await;
    assert_notice(&state, &maker, &receipt.key, "decline of").await;
}

async fn assert_notice(state: &LibraryState, agent: &Caller, key: &str, action: &str) {
    let notices = list_arrivals(state, agent, None).await.unwrap();
    let items: Vec<_> = notices
        .items
        .iter()
        .filter(|item| item.kind == "not_me")
        .collect();
    assert_eq!(items.len(), 1, "{notices:?}");
    let words = items[0].words.as_deref().unwrap();
    assert!(
        words.starts_with(&format!("The {action} {key}'s v1 was taken back by ")),
        "{words}"
    );
    assert!(words.ends_with(" (Not me)."), "{words}");
}

pub(super) async fn assert_standalone_states(
    fixture: &Fixture,
    (state, maker, relayer, other): (&LibraryState, &Caller, &Caller, &Caller),
    other_decision: &str,
) {
    list_arrivals(state, maker, None).await.unwrap();
    let delivered = finish_reviewed(state, maker, "Standalone verdict", false).await;
    let id = delivered.read.task.task_id.expose();
    let accepted = relay_accept(state, relayer, id, Some(ACCEPT_WORDS)).await;
    let target = DecisionTarget::Task {
        task_id: verdict_task_id(fixture, &accepted.verdict.id).await,
        decision_id: Uuid::parse_str(&accepted.verdict.id).unwrap(),
    };
    let crossed = DecisionTarget::Task {
        task_id: verdict_task_id(fixture, other_decision).await,
        decision_id: Uuid::parse_str(&accepted.verdict.id).unwrap(),
    };
    check_standalone_read(
        fixture,
        (state, relayer, other),
        (id, target, crossed),
        "available",
    )
    .await;
    void_task_verdict(state, &fixture.person, id, &accepted.verdict.id).await;
    check_standalone_read(
        fixture,
        (state, relayer, other),
        (id, target, crossed),
        "voided",
    )
    .await;

    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "task.verdict_voided"
    })
    .await
    .unwrap();
    let voids: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "task.verdict_voided")
        .collect();
    assert_eq!(voids.len(), 1);
    assert_eq!(voids[0].metadata["decision"], accepted.verdict.id);
    assert_eq!(voids[0].metadata["agent"], relayer.agent().unwrap());
    assert!(!voids[0].metadata.contains_key("request"));
    assert!(voids[0].recipients.is_empty());
    assert_notice(state, maker, &accepted.key, "acceptance of").await;
}

async fn verdict_task_id(fixture: &Fixture, decision: &str) -> Uuid {
    let matches = |event: &lorebay_core::Event| {
        event.kind == "task.accepted"
            && event
                .metadata
                .get("decision")
                .and_then(serde_json::Value::as_str)
                == Some(decision)
    };
    let events = wait_for_events(&fixture.database, 1, matches)
        .await
        .unwrap();
    events
        .iter()
        .find(|event| matches(event))
        .unwrap()
        .refs
        .record
        .as_ref()
        .unwrap()
        .id
}

async fn check_standalone_read(
    fixture: &Fixture,
    (state, relayer, other): (&LibraryState, &Caller, &Caller),
    (id, target, crossed): (&str, DecisionTarget, DecisionTarget),
    expected: &str,
) {
    let owner = &fixture.person;
    let read = read_task(state, owner, SPACE, id, None).await.unwrap();
    let not_me = read.task.verdicts[0].not_me.as_ref().unwrap();
    assert_eq!(not_me.state, expected);
    assert_eq!(not_me.operation, "not_me_task");
    assert_eq!(not_me.task.as_ref().unwrap().task_id, id);
    for reader in [relayer, other] {
        let hidden = read_task(state, reader, SPACE, id, None).await.unwrap();
        assert!(hidden.task.verdicts[0].not_me.is_none());
    }
    let tenant = Uuid::parse_str(&owner.tenant_id).unwrap();
    let owner_id = Uuid::parse_str(owner.person_id()).unwrap();
    let states = read_not_me_states(
        &fixture.database,
        tenant,
        owner_id,
        &[target, crossed],
        state.settings(),
    )
    .await
    .unwrap();
    assert!(matches!(&states[&target], NotMeRead::State(status) if status.state == expected));
    assert!(matches!(states[&crossed], NotMeRead::NotFound));
}

#[tokio::test]
async fn not_me_task_refusals_leave_verdicts_standing() {
    with_sqlite(async |fixture, _| refusals(fixture).await).await;
    with_postgres(refusals).await;
}

async fn refusals(fixture: &Fixture) {
    let (state, maker) = setup(fixture).await;
    let relayer = moss(fixture, &maker).await;
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    let other = person(fixture, "sam").await.unwrap();
    member(fixture, "sam", SpaceRole::Owner).await.unwrap();
    let standalone = finish_reviewed(&state, &maker, "Exact standalone verdict", false).await;
    let standalone_id = standalone.read.task.task_id.expose();
    let relayed = relay_accept(&state, &relayer, standalone_id, Some(ACCEPT_WORDS)).await;
    let with_request = finish_reviewed(&state, &maker, "Exact requested verdict", true).await;
    let requested_id = with_request.read.task.task_id.expose();
    let requested = relay_accept(&state, &relayer, requested_id, Some(ACCEPT_WORDS)).await;
    let direct = finish_reviewed(&state, &maker, "Exact direct verdict", false).await;
    let direct_id = direct.read.task.task_id.expose();
    let own = relay_accept(&state, &fixture.person, direct_id, None).await;
    let offered = preview(&state, &fixture.person, standalone_id, &relayed.verdict.id).await;
    let owner = &fixture.person;
    assert_refusals(
        &state,
        (owner, &relayer, &viewer, &other),
        (direct_id, requested_id, standalone_id),
        (&own.verdict.id, &requested.verdict.id, &relayed.verdict.id),
        offered,
    )
    .await;
    let read = read_task(&state, owner, SPACE, standalone_id, None)
        .await
        .unwrap();
    assert!(read.task.verdicts[0].voided_by.is_none());
    void_task_verdict(&state, owner, standalone_id, &relayed.verdict.id).await;
    let repeated = take_back(&state, owner, standalone_id, &relayed.verdict.id, None)
        .await
        .unwrap_err();
    assert!(matches!(repeated, PersonRequestError::NotFound));
}

async fn assert_refusals(
    state: &LibraryState,
    (owner, relayer, viewer, other): (&Caller, &Caller, &Caller, &Caller),
    (direct, requested, standalone): (&str, &str, &str),
    (own, request_verdict, relayed): (&str, &str, &str),
    offered: Vec<String>,
) {
    let cases = [
        (owner, direct, own, None, "validation.failed"),
        (owner, requested, request_verdict, None, "validation.failed"),
        (
            relayer,
            standalone,
            relayed,
            Some(offered),
            "validation.failed",
        ),
        (viewer, standalone, relayed, None, "access.role_not_allowed"),
        (other, standalone, relayed, None, "person_request.not_found"),
        (owner, direct, relayed, None, "person_request.not_found"),
    ];
    for (caller, task, decision, preview, code) in cases {
        let error = take_back(state, caller, task, decision, preview)
            .await
            .unwrap_err();
        assert_eq!(error.code(), code, "{error:?}");
        if decision == request_verdict {
            assert!(error.message().english().contains("not_me_request"));
        }
    }
}
