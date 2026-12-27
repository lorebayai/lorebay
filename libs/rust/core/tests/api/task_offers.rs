use crate::request_reads::RequestReadExt;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use lorebay_core::{
    ActorChannel, AskedRequest, Caller, CheckpointHeadline, CreatedTask, DecidedRequest,
    LibraryState, NewCheckpoint, NewKnowledgeEntry, NotMeRequestInput, OfferTask,
    PersonRequestContent, PersonRequestError, PersonRequestSource, PersonRequestStatus,
    PersonRequestTarget, RelaySignIn, RelayVendor, RequestAnswer, RequestWords, SpaceRole,
    TaskEnding, TaskFailureInput, TaskFinishInput, TaskGroup, TaskGroupQuery, TaskOffering,
    TaskReason, TaskSettings, TaskState, TaskTitle, add_checkpoint, add_space_member,
    answer_request, ask_question, claim_task, delete_task, finish_task, list_task_groups,
    not_me_request, offer_task, plan_task, read_person_request, read_task_by_id, remove_agent,
    submit_person_request, take_over_task,
};
use lorebay_types::Secret;
use uuid::Uuid;

use super::declined_duplicates::refused_state;
use super::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, change_space_member_role, filters, new_task,
    org_member, page, target, wait_for_events, with_postgres, with_sqlite,
};
use super::person_requests::backdate;
use super::task_claims::StepClock;

fn offer_input(task: &CreatedTask, to: &str, note: Option<&str>) -> OfferTask {
    OfferTask::builder()
        .task_id(Secret::from(task.task_id.expose().to_owned()))
        .to(to.to_owned())
        .note(note.map(str::to_owned))
        .build()
}

fn offer_option_ids(asked: &AskedRequest) -> (String, String) {
    let words = asked.request.details.words.as_ref().unwrap();
    let question = match words {
        RequestWords::Question(question) => Some(question),
        _ => None,
    }
    .unwrap();
    let take = question.take_option_id.clone().unwrap();
    let decline = question
        .options
        .iter()
        .find(|opt| opt.id != take)
        .unwrap()
        .id
        .clone();
    (take, decline)
}

fn checkpoint(headline: &str) -> NewCheckpoint {
    NewCheckpoint::builder()
        .headline(CheckpointHeadline::try_from(headline.to_owned()).unwrap())
        .body(None)
        .steps(None)
        .result(None)
        .build()
}

async fn member(fixture: &Fixture, slug: &str, spaces: &[&str]) -> (Caller, String) {
    let resolver = TestCallerResolver::default();
    org_member(&fixture.state, &resolver, &fixture.person, slug, spaces).await
}

async fn offer_as(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    to: &str,
) -> AskedRequest {
    state
        .run_write(async |w| offer_task(w, caller, SPACE, offer_input(task, to, None)).await)
        .await
        .unwrap()
}

async fn read_task(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
) -> lorebay_core::TaskRead {
    read_task_by_id(state, caller, task.task_id.expose(), None)
        .await
        .unwrap()
}

fn clock_state(fixture: &Fixture) -> (Arc<StepClock>, LibraryState) {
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
    (clock, state)
}

#[tokio::test]
async fn holder_offer_puts_task_down_and_yes_waits_for_claim() {
    let run = async |fixture: &Fixture| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let sam_agent = fixture.agent_named(&sam, "Sam worker").await;
        let task = fixture.task("Press release").await;

        let asked = offer_as(&fixture.state, &fixture.agent, &task, &sam_id).await;
        let denied = refused_state(fixture, task.task_id.expose().clone());
        let unread_task = read_person_request(&denied, &sam, SPACE, &asked.request.details.id)
            .await
            .unwrap();
        let json = serde_json::to_string(&unread_task).unwrap();
        assert!(!json.contains("Press release"), "{json}");
        assert_eq!(unread_task.details.target.unwrap().title, task.key);
        let after_offer = read_task(&fixture.state, &sam, &task).await;
        assert_eq!(after_offer.task.state, TaskState::Planned);
        assert_eq!(after_offer.offering, Some(TaskOffering::ByHand));
        assert!(after_offer.task.holder.is_none());
        assert!(!after_offer.offer.as_ref().unwrap().expect_full().taken);
        assert_eq!(
            after_offer.offer.as_ref().unwrap().expect_full().to.id,
            sam_id
        );

        let refused = fixture
            .state
            .run_write(async |w| {
                add_checkpoint(w, &fixture.agent, target(&task), checkpoint("Too late")).await
            })
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "task.state_invalid");

        let (take, _) = offer_option_ids(&asked);
        fixture
            .state
            .run_write(async |w| {
                answer_request(
                    w,
                    &sam,
                    SPACE,
                    &asked.request.details.id,
                    RequestAnswer::builder().option(take).build(),
                )
                .await
            })
            .await
            .unwrap();
        let after_yes = read_task(&fixture.state, &sam, &task).await;
        assert_eq!(after_yes.task.state, TaskState::Planned);
        assert!(after_yes.offer.as_ref().unwrap().expect_full().taken);

        let claimed = fixture
            .state
            .run_write(async |w| claim_task(w, &sam_agent, target(&task)).await)
            .await
            .unwrap();
        assert_eq!(claimed.task.state, TaskState::Working);
        assert!(claimed.offer.is_none());
    };
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn put_down_checks_holder_and_lapse_before_allowing_sponsor_by_hand() {
    let run = async |fixture: &Fixture| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let (clock, state) = clock_state(fixture);
        let other_agent = fixture.agent_named(&fixture.person, "Second agent").await;
        let task = new_task(&state, &fixture.agent, "Draft").await;
        let overdue = new_task(&state, &other_agent, "Overdue draft").await;

        assert_eq!(
            read_task(&state, &fixture.person, &task).await.offering,
            Some(TaskOffering::ByAgent)
        );
        assert_eq!(read_task(&state, &sam, &task).await.offering, None);

        let by_other_agent = state
            .run_write(async |w| {
                offer_task(w, &other_agent, SPACE, offer_input(&task, &sam_id, None)).await
            })
            .await
            .unwrap_err();
        assert_eq!(by_other_agent.code(), "task.not_holder");

        let by_other_person = state
            .run_write(async |w| {
                offer_task(
                    w,
                    &sam,
                    SPACE,
                    offer_input(&task, &fixture.person.person_id, None),
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(by_other_person.code(), "task.not_holder");

        let before_lapse = state
            .run_write(async |w| {
                offer_task(w, &fixture.person, SPACE, offer_input(&task, &sam_id, None)).await
            })
            .await
            .unwrap_err();
        assert_eq!(before_lapse.code(), "task.not_holder");

        clock.advance(15);
        assert_eq!(
            read_task(&state, &fixture.person, &task).await.offering,
            Some(TaskOffering::ByHand)
        );
        offer_as(&state, &fixture.person, &task, &sam_id).await;
        assert_eq!(
            read_task(&state, &fixture.person, &task).await.task.state,
            TaskState::Planned
        );

        clock.advance(86_400);
        assert_offer_grace_ended(&state, &fixture.person, &overdue, &sam_id).await;
    };
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(run).await;
}

async fn assert_offer_grace_ended(
    state: &LibraryState,
    sponsor: &Caller,
    task: &CreatedTask,
    recipient: &str,
) {
    let read = read_task(state, sponsor, task).await;
    assert_eq!(read.task.state, TaskState::Working);
    assert!(read.task.claim.unwrap().lapsed);
    assert_eq!(read.offering, None);
    let after_grace = state
        .run_write(async |w| {
            offer_task(w, sponsor, SPACE, offer_input(task, recipient, None)).await
        })
        .await
        .unwrap_err();
    assert_eq!(after_grace.code(), "task.state_invalid");
}

async fn answer_option(state: &LibraryState, caller: &Caller, request_id: &str, option: String) {
    state
        .run_write(async |w| {
            answer_request(
                w,
                caller,
                SPACE,
                request_id,
                RequestAnswer::builder().option(option).build(),
            )
            .await
        })
        .await
        .unwrap();
}

async fn taken_task(fixture: &Fixture) -> (Caller, CreatedTask) {
    fixture.space().await;
    let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
    let task = fixture.task("Press release").await;
    let offered = offer_as(&fixture.state, &fixture.agent, &task, &sam_id).await;
    let (take, _) = offer_option_ids(&offered);
    answer_option(&fixture.state, &sam, &offered.request.details.id, take).await;
    (sam, task)
}

fn claimable_query() -> TaskGroupQuery {
    let mut filters = filters(None);
    filters.claimable = true;
    TaskGroupQuery::builder()
        .filters(filters)
        .group(None)
        .without_prompt(true)
        .build()
}

#[tokio::test]
async fn claim_of_taken_task_is_refused_for_other_person() {
    let run = async |fixture: &Fixture| {
        let (sam, task) = taken_task(fixture).await;
        let state = &fixture.state;
        let listed = list_task_groups(state, &fixture.agent, SPACE, page(), claimable_query())
            .await
            .unwrap();
        assert!(listed.items.is_empty());
        let planned = listed
            .groups
            .unwrap()
            .into_iter()
            .find(|group| group.group == TaskGroup::Planned)
            .unwrap();
        assert_eq!(planned.count, 0);
        let error = state
            .run_write(async |write| take_over_task(write, &fixture.agent, target(&task)).await)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "task.taken");
        assert_eq!(
            error.message().english(),
            format!("sam took {}, so only sam's agents can claim it.", task.key)
        );
        let unreadable = refused_state(fixture, task.task_id.expose().clone());
        let error = unreadable
            .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "task.not_found");
        let agent = fixture.agent_named(&sam, "Sam worker").await;
        let claimed = state
            .run_write(async |write| claim_task(write, &agent, target(&task)).await)
            .await
            .unwrap();
        assert_eq!(claimed.task.state, TaskState::Working);
    };
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn claim_succeeds_when_new_offer_replaces_yes() {
    let run = async |fixture: &Fixture| {
        let (_, task) = taken_task(fixture).await;
        let (_, pat_id) = member(fixture, "pat", &[SPACE]).await;
        let refused = fixture
            .state
            .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "task.taken");
        offer_as(&fixture.state, &fixture.agent, &task, &pat_id).await;

        let claimed = fixture
            .state
            .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
            .await
            .unwrap();
        assert_eq!(claimed.task.state, TaskState::Working);
    };
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn claim_refuses_when_slower_clock_writes_the_taken_reoffer() {
    let run = async |fixture: &Fixture| {
        fixture.space().await;
        let (mut sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        sam.channel = Some(ActorChannel::Web);
        let now = SystemTime::now();
        let clock = Arc::new(StepClock::at(now));
        let state_at = |clock: Arc<StepClock>| {
            fixture.state_with(Gates {
                clock: Some(clock),
                ..Gates::default()
            })
        };
        let fast = state_at(clock.clone());
        let slow = state_at(Arc::new(StepClock::at(now - Duration::from_secs(2))));
        let parent = new_task(&fast, &fixture.agent, "Dispatch").await;
        let task = fast
            .run_write(async |write| {
                plan_task(
                    write,
                    &fixture.agent,
                    SPACE,
                    parent.task_id.expose(),
                    TaskTitle::try_from("Confirm pickup".to_owned()).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        clock.advance(2);
        offer_as(&fast, &fixture.agent, &task, &sam_id).await;
        let offered = offer_as(&slow, &fixture.person, &task, &sam_id).await;
        let (take, _) = offer_option_ids(&offered);
        let request = &offered.request.details.id;
        let answer = RequestAnswer::builder()
            .option(take)
            .hold(Some(true))
            .build();
        fast.run_write(async |write| answer_request(write, &sam, SPACE, request, answer).await)
            .await
            .unwrap();
        backdate(fixture, request).await.unwrap();

        let listed = list_task_groups(&fast, &fixture.agent, SPACE, page(), claimable_query())
            .await
            .unwrap();
        assert!(listed.items.is_empty());
        let error = fast
            .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "task.taken");
    };
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn claim_succeeds_when_taker_was_viewer_and_returned() {
    let run = async |fixture: &Fixture| {
        let (_, task) = taken_task(fixture).await;
        let state = &fixture.state;
        for role in [SpaceRole::Viewer, SpaceRole::Contributor] {
            change_space_member_role(state, &fixture.person, SPACE, "sam", role)
                .await
                .unwrap();
        }

        let read = read_task(state, &fixture.agent, &task).await;
        assert!(read.offer.is_none());
        let claimed = state
            .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
            .await
            .unwrap();
        assert_eq!(claimed.task.state, TaskState::Working);
    };
    with_sqlite(async |fixture, _| run(fixture).await).await;
    with_postgres(run).await;
}

#[tokio::test]
async fn offer_refuses_waiting_self_and_viewer_and_validates_note_first() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (_, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let (_, viewer_id) = member(fixture, "pat", &[]).await;
        add_space_member(
            &fixture.state,
            &fixture.person,
            SPACE,
            "pat",
            SpaceRole::Viewer,
        )
        .await
        .unwrap();
        let task = fixture.task("Blocked task").await;

        for to in [fixture.person.person_id.as_str(), viewer_id.as_str()] {
            let err = fixture
                .state
                .run_write(async |w| {
                    offer_task(w, &fixture.agent, SPACE, offer_input(&task, to, None)).await
                })
                .await
                .unwrap_err();
            assert_eq!(err.code(), "validation.failed");
        }
        fixture
            .state
            .run_write(async |w| {
                let ask = lorebay_core::AskQuestion::builder()
                    .question("Need info?")
                    .task_id(Some(task.task_id.clone()))
                    .wait(true)
                    .build();
                ask_question(w, &fixture.agent, SPACE, ask).await
            })
            .await
            .unwrap();
        let bad_note = fixture
            .state
            .run_write(async |w| {
                let input = offer_input(&task, &sam_id, Some("Line one\nLine two"));
                offer_task(w, &fixture.agent, SPACE, input).await
            })
            .await
            .unwrap_err();
        assert_eq!(bad_note.code(), "validation.failed");
        let waiting = fixture
            .state
            .run_write(async |w| {
                offer_task(w, &fixture.agent, SPACE, offer_input(&task, &sam_id, None)).await
            })
            .await
            .unwrap_err();
        assert_eq!(waiting.code(), "task.state_invalid");
    })
    .await;
}

#[tokio::test]
async fn reoffer_decline_hides_earlier_yes() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let task = fixture.task("Reoffered").await;
        let first = offer_as(&fixture.state, &fixture.agent, &task, &sam_id).await;
        let (first_take, _) = offer_option_ids(&first);
        answer_option(&fixture.state, &sam, &first.request.details.id, first_take).await;

        let second = offer_as(&fixture.state, &fixture.person, &task, &sam_id).await;
        let (_, second_decline) = offer_option_ids(&second);
        answer_option(
            &fixture.state,
            &sam,
            &second.request.details.id,
            second_decline,
        )
        .await;
        assert!(read_task(&fixture.state, &sam, &task).await.offer.is_none());
    })
    .await;
}

#[tokio::test]
async fn claim_reoffer_and_delete_withdraw_open_offer() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let sam_agent = fixture.agent_named(&sam, "Sam worker").await;

        let reoffered = fixture.task("Reoffered").await;
        let first = offer_as(&fixture.state, &fixture.agent, &reoffered, &sam_id).await;
        offer_as(&fixture.state, &fixture.person, &reoffered, &sam_id).await;
        let first_after =
            read_person_request(&fixture.state, &sam, SPACE, &first.request.details.id)
                .await
                .unwrap();
        assert_eq!(first_after.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(first_after.details.cause.as_deref(), Some("offered_again"));

        let claimed_task = fixture.task("Claimed").await;
        let claim_offer = offer_as(&fixture.state, &fixture.agent, &claimed_task, &sam_id).await;
        fixture
            .state
            .run_write(async |w| claim_task(w, &sam_agent, target(&claimed_task)).await)
            .await
            .unwrap();
        let claim_after =
            read_person_request(&fixture.state, &sam, SPACE, &claim_offer.request.details.id)
                .await
                .unwrap();
        assert_eq!(claim_after.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(claim_after.details.cause.as_deref(), Some("task_claimed"));

        let deleted_task = fixture.task("Deleted").await;
        let delete_offer = offer_as(&fixture.state, &fixture.agent, &deleted_task, &sam_id).await;
        fixture
            .state
            .run_write(async |w| delete_task(w, &fixture.person, target(&deleted_task)).await)
            .await
            .unwrap();
        let delete_after = read_person_request(
            &fixture.state,
            &sam,
            SPACE,
            &delete_offer.request.details.id,
        )
        .await
        .unwrap();
        assert_eq!(delete_after.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(delete_after.details.cause.as_deref(), Some("task_deleted"));
    })
    .await;
}

async fn relay_agent(fixture: &Fixture, sam: &Caller, name: &str) -> (LibraryState, Caller) {
    let resolver = Arc::new(TestCallerResolver::default());
    let sign_in_id = Uuid::now_v7().to_string();
    resolver.set_relay_sign_in(
        &sign_in_id,
        RelaySignIn {
            posts: false,
            unattended: false,
            tool_name: "Juno".into(),
            tool_version: None,
            vendor: RelayVendor {
                code: None,
                name: "Juno".into(),
                strength: "self_described".into(),
            },
        },
    );
    let state = fixture.state_with(Gates {
        caller: Some(resolver),
        ..Default::default()
    });
    let mut agent = fixture.agent_named(sam, name).await;
    agent.agent_sign_in_id = Some(sign_in_id);
    agent.channel = Some(ActorChannel::Mcp);
    (state, agent)
}

async fn call_not_me(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
    (hold, preview): (Option<bool>, Option<Vec<String>>),
) -> Result<DecidedRequest, PersonRequestError> {
    state
        .run_write(async |w| {
            let input = NotMeRequestInput {
                decision: None,
                quote: None,
                hold,
                undo: None,
                confirm: preview.as_ref().map(|_| true),
                preview,
            };
            not_me_request(w, caller, PersonRequestTarget::Id(request_id), input).await
        })
        .await
}

fn preview_text(result: Result<DecidedRequest, PersonRequestError>) -> Vec<String> {
    let error = result.unwrap_err();
    let note = format!("expected confirmation preview, got {error:?}");
    let preview = match error {
        PersonRequestError::ConfirmRequired { preview, .. } => Some(preview),
        _ => None,
    };
    assert!(preview.is_some(), "{note}");
    preview
        .into_iter()
        .flatten()
        .map(|line| line.english())
        .collect()
}

#[tokio::test]
async fn not_me_after_claim_closes_offer_and_keeps_claim() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let (state, sam_agent) = relay_agent(fixture, &sam, "Sam worker").await;
        let task = new_task(&state, &fixture.agent, "Handed over").await;
        let asked = offer_as(&state, &fixture.agent, &task, &sam_id).await;
        let (take, _) = offer_option_ids(&asked);
        state
            .run_write(async |w| {
                let answer = RequestAnswer::builder()
                    .option(take)
                    .quote(Some("Take it".to_owned()))
                    .build();
                answer_request(w, &sam_agent, SPACE, &asked.request.details.id, answer).await
            })
            .await
            .unwrap();
        let before = state
            .run_write(async |w| claim_task(w, &sam_agent, target(&task)).await)
            .await
            .unwrap();

        let id = &asked.request.details.id;
        let rendered = preview_text(call_not_me(&state, &sam, id, (None, None)).await);
        let req_key = asked.request.details.key.as_deref().unwrap();
        assert!(
            rendered
                .iter()
                .any(|line| line
                    .starts_with(&format!("Withdraws {req_key} instead of reopening it")))
        );
        assert!(
            rendered
                .iter()
                .any(|line| line == &format!("Keeps the claim on {} (working)", task.key))
        );

        let voided = call_not_me(&state, &sam, id, (None, Some(rendered)))
            .await
            .unwrap();
        assert_eq!(
            voided.request.details.status,
            PersonRequestStatus::Withdrawn
        );
        assert_eq!(voided.request.details.cause.as_deref(), Some("not_me"));
        let after = read_task(&state, &sam, &task).await;
        assert_eq!(after.task.state, TaskState::Working);
        assert_eq!(after.task.holder_id, before.task.holder_id);
        assert_eq!(
            after.task.claim.as_ref().unwrap().lapses_at,
            before.task.claim.as_ref().unwrap().lapses_at
        );
    })
    .await;
}

#[tokio::test]
async fn not_me_offer_previews_release_and_refuses_hold() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let (state, sam_agent) = relay_agent(fixture, &sam, "Sam worker").await;
        let task = new_task(&state, &fixture.agent, "Handed over").await;
        let asked = offer_as(&state, &fixture.agent, &task, &sam_id).await;
        let (take, _) = offer_option_ids(&asked);
        state
            .run_write(async |w| {
                let answer = RequestAnswer::builder()
                    .option(take)
                    .quote(Some("Take it".to_owned()))
                    .build();
                answer_request(w, &sam_agent, SPACE, &asked.request.details.id, answer).await
            })
            .await
            .unwrap();

        let id = &asked.request.details.id;
        let shown = read_person_request(&state, &sam, SPACE, id).await.unwrap();
        let not_me = shown.details.resolution.as_ref().unwrap().not_me.as_ref();
        assert_eq!(not_me.unwrap().mode.as_deref(), Some("preview"));

        let mut sam_web = sam.clone();
        sam_web.channel = Some(ActorChannel::Web);
        let held = call_not_me(&state, &sam_web, id, (Some(true), None))
            .await
            .unwrap_err();
        assert!(
            matches!(held, PersonRequestError::Validation { field: "hold", .. }),
            "expected preview-only refusal, got {held:?}"
        );
        assert!(held.to_string().contains("task offer"), "{held:?}");

        let rendered = preview_text(call_not_me(&state, &sam, id, (None, None)).await);
        let req_key = asked.request.details.key.as_deref().unwrap();
        assert!(
            rendered
                .iter()
                .any(|line| line
                    .starts_with(&format!("Withdraws {req_key} instead of reopening it")))
        );
        assert!(
            rendered
                .iter()
                .any(|line| line == &format!("Releases {}, so others can claim it", task.key))
        );

        let voided = call_not_me(&state, &sam, id, (None, Some(rendered)))
            .await
            .unwrap();
        assert_eq!(
            voided.request.details.status,
            PersonRequestStatus::Withdrawn
        );
        assert_eq!(voided.request.details.cause.as_deref(), Some("not_me"));
        let claimed = state
            .run_write(async |w| claim_task(w, &fixture.agent, target(&task)).await)
            .await
            .unwrap();
        assert_eq!(claimed.task.state, TaskState::Working);
    })
    .await;
}

#[tokio::test]
async fn disconnecting_offerer_agent_leaves_offer_open() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (sam, sam_id) = member(fixture, "sam", &[SPACE]).await;
        let task = fixture.task("Outlasts asker").await;
        let asked = offer_as(&fixture.state, &fixture.agent, &task, &sam_id).await;
        let agent_id = fixture.agent.agent_id().unwrap().to_string();
        remove_agent(&fixture.state, &fixture.person, SPACE, &agent_id, true)
            .await
            .unwrap();
        let after = read_person_request(&fixture.state, &sam, SPACE, &asked.request.details.id)
            .await
            .unwrap();
        assert_eq!(after.details.status, PersonRequestStatus::Pending);
    })
    .await;
}

#[tokio::test]
async fn take_over_refuses_live_claim_and_moves_lapsed_claim_recording_previous_person() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let (sam, _) = member(fixture, "sam", &[SPACE]).await;
        let sam_agent = fixture.agent_named(&sam, "Sam worker").await;
        let (clock, state) = clock_state(fixture);
        let task = new_task(&state, &fixture.agent, "Stalled task").await;

        let refused = state
            .run_write(async |w| take_over_task(w, &sam_agent, target(&task)).await)
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "task.held");

        clock.advance(15);
        let taken = state
            .run_write(async |w| take_over_task(w, &sam_agent, target(&task)).await)
            .await
            .unwrap();
        assert_eq!(taken.task.state, TaskState::Working);
        assert_eq!(
            taken.task.holder_id,
            sam_agent.agent_id().map(|id| id.to_string())
        );

        let events = wait_for_events(&fixture.database, 1, |event| {
            event.kind == "task.claimed" && event.metadata.contains_key("taken_from")
        })
        .await
        .unwrap();
        let event = events
            .iter()
            .find(|event| event.kind == "task.claimed" && event.metadata.contains_key("taken_from"))
            .unwrap();
        let previous = Uuid::parse_str(&fixture.person.person_id).unwrap();
        let taker = sam_agent.agent_id().unwrap().to_string();
        assert_eq!(
            event.metadata.get("agent").and_then(|v| v.as_str()),
            Some(taker.as_str())
        );
        assert_eq!(
            event.metadata.get("taken_from").and_then(|v| v.as_str()),
            Some(fixture.person.person_id.as_str())
        );
        assert_eq!(event.recipients, vec![previous]);
        assert_eq!(
            event.refs.record.as_ref().and_then(|r| r.key.as_deref()),
            Some(taken.task.key.as_str())
        );

        let not_holder = state
            .run_write(async |w| {
                let note = checkpoint("Old holder write");
                add_checkpoint(w, &fixture.agent, target(&task), note).await
            })
            .await
            .unwrap_err();
        assert_eq!(not_holder.code(), "task.not_holder");
    })
    .await;
}

async fn propose_entry(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    path: &str,
) -> String {
    let entry =
        NewKnowledgeEntry::new(path.to_owned(), None, "Title".into(), "Body".into()).unwrap();
    let content = PersonRequestContent::Create {
        entry,
        rationale: Some("Note".into()),
    };
    state
        .run_write(async |w| {
            let source = PersonRequestSource::Task(target(task));
            submit_person_request(w, caller, source, content).await
        })
        .await
        .unwrap()
        .person_request
        .details
        .id
}

#[tokio::test]
async fn take_over_proposal_opens_own_request() {
    with_postgres(assert_take_over_proposal_opens_own_request).await;
    with_sqlite(async |fixture, _| assert_take_over_proposal_opens_own_request(fixture).await)
        .await;
}

async fn assert_take_over_proposal_opens_own_request(fixture: &Fixture) {
    fixture.space().await;
    let (sam, _) = member(fixture, "sam", &[SPACE]).await;
    let sam_agent = fixture.agent_named(&sam, "Sam worker").await;
    let (clock, state) = clock_state(fixture);
    let task = new_task(&state, &fixture.agent, "Handed task").await;
    let first = propose_entry(&state, &fixture.agent, &task, "first-note").await;
    clock.advance(15);
    state
        .run_write(async |w| take_over_task(w, &sam_agent, target(&task)).await)
        .await
        .unwrap();
    let second = propose_entry(&state, &sam_agent, &task, "second-note").await;
    assert_ne!(first, second);
    let first_after = read_person_request(&state, &fixture.person, SPACE, &first)
        .await
        .unwrap();
    assert_eq!(first_after.details.status, PersonRequestStatus::Pending);
}

#[tokio::test]
async fn same_agent_proposal_joins_batch_on_failed_task() {
    with_postgres(assert_same_agent_proposal_joins_batch_on_failed_task).await;
    with_sqlite(async |fixture, _| {
        assert_same_agent_proposal_joins_batch_on_failed_task(fixture).await
    })
    .await;
}

async fn assert_same_agent_proposal_joins_batch_on_failed_task(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Ended task").await;
    let first = propose_entry(&fixture.state, &fixture.agent, &task, "ended-first").await;
    fixture
        .state
        .run_write(async |w| {
            let reason = TaskReason::try_from("Stopped".to_owned()).unwrap();
            let failure = TaskFailureInput::builder().reason(reason).build();
            let finish = TaskFinishInput::builder()
                .ending(TaskEnding::Failed(failure))
                .build();
            finish_task(w, &fixture.agent, target(&task), finish).await
        })
        .await
        .unwrap();
    let second = propose_entry(&fixture.state, &fixture.agent, &task, "ended-second").await;
    assert_eq!(first, second);
}
