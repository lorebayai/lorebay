use std::collections::HashMap;
use std::iter::once;
use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    ActorChannel, AllowAll, AskedRequest, AttachmentKind, Caller, DecisionPages, DecisionTarget,
    DisplayNameChange, Event, FileAt, FileDetailBody, FormAnswer, FormOffer, FormOutcome,
    KnowledgeChanges, KnowledgeProposalEntryFile, KnowledgeTarget, KnowledgeVersionKind,
    KnowledgeWriteOutcome, LibraryState, NewTask, NotMeKnowledgeInput, NotMeRead,
    NotMeRequestInput, PageOptions, PersonRequest, PersonRequestContent, PersonRequestError,
    PersonRequestFilters, PersonRequestRejection, PersonRequestSource, PersonRequestStatus,
    PersonRequestTarget, Position, RelaySignIn, RelayVendor, RequestAnswer, RequestAsker,
    SpaceHoldScope, SpaceRole, SubmittedPersonRequest, TaskEnding, TaskFailureInput,
    TaskFinishInput, TaskReason, TextSettings, VersionedKnowledgeTarget, WaitingRequestFilters,
    add_pin, add_space_member, answer_request, answer_request_in_form, answer_request_in_namespace,
    approve_person_request, ask_task_sponsor, change_knowledge_entry, change_space_hold,
    create_task, delete_knowledge_entry, erase_record_field, finish_task, get_goal,
    list_agent_waiting_requests, list_person_requests, not_me_knowledge, not_me_request,
    read_decisions_in, read_events, read_form_offer, read_knowledge_entry, read_not_me_states,
    read_person_request, read_space_file_detail, reject_person_request, resolve_operator_record,
    set_goal, submit_person_request, withdraw_person_request,
};
use lorebay_database::begin_read;
use lorebay_http::PageSizes;
use serde_json::json;
use uuid::Uuid;

use crate::catch_up::shared_channel_state;
use crate::goals::input as goal_input;
use crate::knowledge::erase_proposal::erase_text;
use crate::request_reads::RequestReadExt;
use crate::space_hold::hold_for_review;
use crate::task_claims::StepClock;

use super::super::catch_up::{flat_lines, index_feed, mark};
use super::super::helpers::{
    Fixture, Gates, JournalingBlobStore, RefuseRead, SPACE, TestCallerResolver, browser, page,
    target as task_target, title, wait_for_events, with_postgres, with_sqlite,
};
use super::{questions, writes};
use crate::knowledge::{create, files::attach_using_streams};
use crate::pins::pin_targets;

const WORDS: &str = "Please decline this change.";

#[tokio::test]
async fn answer_request_in_form_records_form_channel_with_not_me() {
    with_sqlite(async |f, _| form_option(f).await).await;
    with_postgres(form_option).await;
}

async fn form_option(fixture: &Fixture) {
    let (state, agent, asked, handle) = form_question(fixture).await;
    let words = serde_json::to_value(&asked.request.details.words).unwrap();
    let input = FormAnswer {
        option: Some(words["options"][0]["id"].as_str().unwrap().into()),
        ..Default::default()
    };
    let result = submit_form(&state, &agent, &handle, input).await.unwrap();
    assert!(matches!(result, FormOutcome::Recorded(_)));
    let read = read_person_request(&state, &fixture.person, SPACE, &asked.request.details.id)
        .await
        .unwrap();
    let resolution = read.details.resolution.as_ref().unwrap();
    assert_eq!(resolution.channel, "in a form in Juno");
    assert_eq!(resolution.channel_code.as_deref(), Some("form"));
    assert_eq!(
        resolution.channel_values,
        json!({"tool":"Juno"}).as_object().unwrap().clone()
    );
    let relay = resolution.relay.as_ref().unwrap();
    assert!(relay.quote.is_none());
    assert!(relay.attribution.is_none());
    assert_eq!(
        serde_json::to_value(resolution).unwrap()["not_me"]["state"],
        "available"
    );
    let page = lorebay_core::list_relayed_decisions(
        &state,
        &fixture.person,
        page(),
        WaitingRequestFilters::default(),
    )
    .await
    .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].expect_full().channel_code, "form");
    assert!(page.items[0].expect_full().relay.attribution.is_none());
    assert_form_moment(fixture, &asked.request.details.id).await;
    let repeated = submit_form(
        &state,
        &agent,
        &handle,
        FormAnswer {
            option: Some(words["options"][0]["id"].as_str().unwrap().into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    assert!(matches!(repeated, FormOutcome::Outcome(_)));
}

async fn assert_form_moment(fixture: &Fixture, request: &str) {
    let id = Uuid::parse_str(request).unwrap();
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    })
    .await
    .unwrap();
    let event = events
        .iter()
        .find(|event| event.kind == "request.resolved")
        .unwrap();
    assert!(
        event
            .recipients
            .contains(&Uuid::parse_str(fixture.person.person_id()).unwrap())
    );
    assert_eq!(event.metadata["recorded_for"], fixture.person.person_id());
}

#[tokio::test]
async fn answer_request_in_form_records_only_written_words() {
    with_sqlite(async |f, _| form_written(f).await).await;
    with_postgres(form_written).await;
}

async fn form_written(fixture: &Fixture) {
    let (state, agent, asked, handle) = form_question(fixture).await;
    let blank = FormAnswer {
        text: Some("  ".into()),
        ..Default::default()
    };
    assert_eq!(
        submit_form(&state, &agent, &handle, blank)
            .await
            .unwrap_err()
            .code(),
        "validation.failed"
    );
    let pending = read_person_request(&state, &fixture.person, SPACE, &asked.request.details.id)
        .await
        .unwrap();
    assert_eq!(pending.details.status, PersonRequestStatus::Pending);
    let answer = FormAnswer {
        text: Some("Take the coastal route.".into()),
        note: Some("  ".into()),
        ..Default::default()
    };
    submit_form(&state, &agent, &handle, answer).await.unwrap();
    let read = read_person_request(&state, &fixture.person, SPACE, &asked.request.details.id)
        .await
        .unwrap();
    let resolution = serde_json::to_value(read.details.resolution.unwrap()).unwrap();
    assert_eq!(resolution["outcome"], "Take the coastal route.");
    assert!(resolution["relay"]["mapped_option"].is_null());
    assert!(resolution["relay"]["quote"].is_null());
}

#[tokio::test]
async fn answer_request_in_form_records_note_as_quote() {
    with_sqlite(async |f, _| form_note(f).await).await;
    with_postgres(form_note).await;
}

async fn form_note(fixture: &Fixture) {
    let (state, agent, asked, handle) = form_question(fixture).await;
    let answer = FormAnswer {
        text: Some("Take the coastal route.".into()),
        note: Some("It has fewer junctions.".into()),
        ..Default::default()
    };
    let recorded = submit_form(&state, &agent, &handle, answer).await.unwrap();
    let recorded = match recorded {
        FormOutcome::Recorded(recorded) => Some(recorded),
        _ => None,
    }
    .unwrap();
    assert_eq!(
        recorded
            .request
            .details
            .resolution
            .as_ref()
            .unwrap()
            .relay
            .as_ref()
            .unwrap()
            .quote
            .as_deref(),
        Some("It has fewer junctions.")
    );
    assert_form_notification(fixture, Some("Take the coastal route.")).await;
    let decision = decision(fixture, &asked.request.details.id).await;
    let reopened = void(&state, &fixture.person, &asked.request.details.id, decision).await;
    assert_eq!(reopened.details.status, PersonRequestStatus::Pending);
    assert!(
        !serde_json::to_string(&reopened.details.taken_back_decisions)
            .unwrap()
            .contains("It has fewer junctions.")
    );
    let page = lorebay_core::list_relayed_decisions(
        &state,
        &fixture.person,
        page(),
        WaitingRequestFilters::default(),
    )
    .await
    .unwrap();
    assert_eq!(page.items[0].expect_full().outcome, "Answered");
    assert_form_notification(fixture, None).await;
}

async fn assert_form_notification(fixture: &Fixture, answer: Option<&str>) {
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.resolved"
    })
    .await
    .unwrap();
    let id = events
        .iter()
        .find(|event| event.kind == "request.resolved")
        .unwrap()
        .id;
    let tx = begin_read(&fixture.database).await.unwrap();
    let settings = fixture.state.settings();
    let reads = read_decisions_in(
        &tx,
        &fixture.person,
        &AllowAll,
        (&settings.web_base.parse().unwrap(), settings),
        &[id],
    )
    .await
    .unwrap();
    assert_eq!(reads[&id].words.as_deref(), answer);
    assert_eq!(reads[&id].voided, answer.is_none());
}

#[tokio::test]
async fn answer_request_in_form_refused_when_due_not_me_reopens() {
    with_sqlite(async |f, _| form_reopened(f).await).await;
    with_postgres(form_reopened).await;
}

async fn form_reopened(fixture: &Fixture) {
    let (state, agent, asked, handle) = form_goal_question(fixture).await;
    let answer = FormAnswer {
        text: Some("Take the coastal route.".into()),
        ..Default::default()
    };
    submit_form(&state, &agent, &handle, answer.clone())
        .await
        .unwrap();
    assert_goal_waiting(&state, &fixture.person, false).await;
    let decision = decision(fixture, &asked.request.details.id).await;
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let input = serde_json::from_value(json!({"decision":decision,"hold":true})).unwrap();
    state
        .run_write(async |write| {
            not_me_request(
                write,
                &web,
                PersonRequestTarget::Id(&asked.request.details.id),
                input,
            )
            .await
        })
        .await
        .unwrap();
    questions::backdate(fixture, &asked.request.details.id)
        .await
        .unwrap();
    assert_read_only_form(&state, &agent, &handle, answer.clone()).await;
    let result = submit_form(&state, &agent, &handle, answer).await.unwrap();
    assert_goal_waiting(&state, &fixture.person, true).await;
    assert!(matches!(result, FormOutcome::Refused { page: Some(_), .. }));
    let read = read_person_request(&state, &fixture.person, SPACE, &asked.request.details.id)
        .await
        .unwrap();
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    assert!(read.details.resolution.is_none());
}

#[tokio::test]
async fn answer_request_in_form_gives_outcome_after_due_web_pick() {
    with_sqlite(async |f, _| form_due_pick(f).await).await;
    with_postgres(form_due_pick).await;
}

async fn form_due_pick(fixture: &Fixture) {
    let (state, agent, asked, handle) = form_question(fixture).await;
    let id = &asked.request.details.id;
    let words = serde_json::to_value(&asked.request.details.words).unwrap();
    let option = words["options"][0]["id"].as_str().unwrap().to_owned();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let input = RequestAnswer {
        option: Some(option.clone()),
        hold: Some(true),
        ..Default::default()
    };
    state
        .run_write(async |write| answer_request(write, &web, SPACE, id, input).await)
        .await
        .unwrap();
    questions::backdate(fixture, id).await.unwrap();
    let offered = read_form_offer(&state, &agent, "ask_question", id)
        .await
        .unwrap();
    let answer = FormAnswer {
        option: Some(option),
        ..Default::default()
    };
    assert_read_only_form(&state, &agent, &handle, answer.clone()).await;
    let result = submit_form(&state, &agent, &handle, answer.clone())
        .await
        .unwrap();
    assert!(matches!(result, FormOutcome::Outcome(_)), "{result:?}");
    assert!(matches!(offered, FormOffer::Outcome), "{offered:?}");
    let read = read_person_request(&state, &fixture.person, SPACE, id)
        .await
        .unwrap();
    assert_eq!(
        read.details.resolution.unwrap().channel_code.as_deref(),
        Some("web")
    );
    hold_for_review(&state, &agent.tenant_id, SpaceHoldScope::Tenant)
        .await
        .unwrap();
    let result = submit_form(&state, &agent, &handle, answer).await.unwrap();
    assert!(matches!(result, FormOutcome::Outcome(_)), "{result:?}");
}

async fn assert_read_only_form(
    state: &LibraryState,
    agent: &Caller,
    handle: &str,
    answer: FormAnswer,
) {
    hold_for_review(state, &agent.tenant_id, SpaceHoldScope::Tenant)
        .await
        .unwrap();
    let result = submit_form(state, agent, handle, answer).await.unwrap();
    assert!(matches!(result, FormOutcome::ReadOnly(_)), "{result:?}");
    change_space_hold(state, &agent.tenant_id, SpaceHoldScope::Tenant, None)
        .await
        .unwrap();
}

async fn form_goal_question(fixture: &Fixture) -> (LibraryState, Caller, AskedRequest, String) {
    fixture.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let (state, agent) = relay_state(
        fixture,
        Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        },
    );
    state
        .run_write(async |write| set_goal(write, &fixture.person, SPACE, goal_input()).await)
        .await
        .unwrap();
    let task = NewTask::builder()
        .title(title("Choose route"))
        .goal(Some("G-1".into()))
        .build();
    let task = state
        .run_write(async |write| create_task(write, &fixture.agent, SPACE, task).await)
        .await
        .unwrap();
    let asked = questions::question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Which route?", "task_id":task.task_id,"wait":true}),
    )
    .await
    .unwrap();
    let handle = form_handle(&state, &agent, &asked.request.details.id).await;
    clock.advance(24 * 3600);
    (state, agent, asked, handle)
}

async fn assert_goal_waiting(state: &LibraryState, person: &Caller, waiting: bool) {
    let goal = get_goal(state, person, SPACE, "G-1", None)
        .await
        .unwrap()
        .goal;
    let mut reasons =
        once(&goal.health.reason).chain(goal.health.fired.iter().map(|rule| &rule.reason));
    assert_eq!(
        reasons.any(|reason| reason.contains("R-1 waiting")),
        waiting,
        "{:?}",
        goal.health
    );
}

async fn form_question(fixture: &Fixture) -> (LibraryState, Caller, AskedRequest, String) {
    let (state, agent) = setup(fixture).await;
    let asked = questions::question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Which route?", "options":[{"label":"East"},{"label":"West"}]}),
    )
    .await
    .unwrap();
    let handle = form_handle(&state, &agent, &asked.request.details.id).await;
    (state, agent, asked, handle)
}

async fn form_handle(state: &LibraryState, agent: &Caller, id: &str) -> String {
    let offer = read_form_offer(state, agent, "ask_question", id)
        .await
        .unwrap();
    match offer {
        FormOffer::Form { request_state, .. } => Some(request_state),
        _ => None,
    }
    .unwrap()
}

async fn submit_form(
    state: &LibraryState,
    agent: &Caller,
    handle: &str,
    answer: FormAnswer,
) -> Result<FormOutcome, PersonRequestError> {
    state
        .run_write(async |write| {
            answer_request_in_form(write, agent, "ask_question", handle, answer).await
        })
        .await
}

pub(super) async fn erase_question_field(
    fixture: &Fixture,
    state: &LibraryState,
    request_id: &str,
    field: &str,
) {
    let record = resolve_operator_record(&fixture.database, request_id)
        .await
        .unwrap();
    let now = (Uuid::now_v7(), lorebay_types::now_millis().unwrap());
    state
        .run_write(async |write| erase_record_field(write, &record, field, now).await)
        .await
        .unwrap();
}

fn expected_removed_line(asked: &AskedRequest) -> String {
    let asker = match &asked.request.details.asker {
        RequestAsker::Agent { name, .. } | RequestAsker::Person { name, .. } => name,
    };
    format!("Question removed · {asker} needs to ask again")
}

#[tokio::test]
async fn read_form_offer_returns_removed_words_when_question_erased() {
    with_sqlite(async |fixture, _| form_offer_when_question_erased(fixture).await).await;
    with_postgres(form_offer_when_question_erased).await;
}

async fn form_offer_when_question_erased(fixture: &Fixture) {
    let (state, agent, asked, _) = form_question(fixture).await;
    erase_question_field(fixture, &state, &asked.request.details.id, "prompt").await;
    let offer = read_form_offer(&state, &agent, "ask_question", &asked.request.details.id)
        .await
        .unwrap();
    assert!(
        matches!(offer, FormOffer::Removed(ref line) if line == &expected_removed_line(&asked)),
        "{offer:?}"
    );

    let second = questions::question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Which backup?", "options":[{"label":"North"},{"label":"South"}]}),
    )
    .await
    .unwrap();
    let _ = form_handle(&state, &agent, &second.request.details.id).await;
    erase_question_field(
        fixture,
        &state,
        &second.request.details.id,
        "options.1.label",
    )
    .await;
    let second_offer = read_form_offer(&state, &agent, "ask_question", &second.request.details.id)
        .await
        .unwrap();
    assert!(
        matches!(second_offer, FormOffer::Removed(ref line) if line == &expected_removed_line(&second)),
        "{second_offer:?}"
    );
}

#[tokio::test]
async fn answer_request_in_form_records_nothing_when_question_erased() {
    with_sqlite(async |fixture, _| form_submit_when_question_erased(fixture).await).await;
    with_postgres(form_submit_when_question_erased).await;
}

async fn form_submit_when_question_erased(fixture: &Fixture) {
    let (state, agent, asked, handle) = form_question(fixture).await;
    let words = serde_json::to_value(&asked.request.details.words).unwrap();
    erase_question_field(fixture, &state, &asked.request.details.id, "prompt").await;
    let input = FormAnswer {
        option: Some(words["options"][0]["id"].as_str().unwrap().into()),
        ..Default::default()
    };
    let outcome = submit_form(&state, &agent, &handle, input).await.unwrap();
    assert!(
        matches!(outcome, FormOutcome::Removed(ref line) if line == &expected_removed_line(&asked)),
        "{outcome:?}"
    );

    let read = read_person_request(&state, &fixture.person, SPACE, &asked.request.details.id)
        .await
        .unwrap();
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    assert!(read.details.resolution.is_none());
    assert!(read.decided_by.is_none());
    assert!(read.decided_at.is_none());
}

#[tokio::test]
async fn list_relayed_decisions_uses_configured_agent_name_limit() {
    with_sqlite(async |fixture, _| relayed_agent_references(fixture).await).await;
    with_postgres(relayed_agent_references).await;
}

async fn relayed_agent_references(fixture: &Fixture) {
    let name = "Équipe de validation des livraisons et du suivi opérationnel pour les intégrations régionales et les appels externes";
    fixture.space().await;
    let (state, sign_in) = relay_state(
        fixture,
        Gates {
            texts: Some(TextSettings::builder().name(150_usize).build()),
            ..Gates::default()
        },
    );
    let agent = Caller {
        agent: fixture.agent_named(&fixture.person, name).await.agent,
        ..sign_in
    };
    let request = super::submit(&state, &fixture.person, "Publish the release notes")
        .await
        .unwrap()
        .person_request;
    decline(&state, &agent, SPACE, &request.details.id).await;

    let short_names = fixture.state_with(Gates {
        texts: Some(TextSettings::builder().name(20_usize).build()),
        ..Gates::default()
    });
    let agent_id = agent.agent_id().unwrap().to_string();
    for (state, reference) in [(&state, name), (&short_names, agent_id.as_str())] {
        let result = lorebay_core::list_relayed_decisions(
            state,
            &fixture.person,
            page(),
            WaitingRequestFilters {
                agent: Some(reference.into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(result.total, 1);
        assert_eq!(
            result.items[0].expect_full().request.as_ref().unwrap().id,
            request.details.id
        );
    }
    let error = lorebay_core::list_relayed_decisions(
        &short_names,
        &fixture.person,
        page(),
        WaitingRequestFilters {
            agent: Some(name.into()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, PersonRequestError::InvalidFilter));
}

#[tokio::test]
async fn list_relayed_decisions_counts_only_visible_rows() {
    with_sqlite(async |fixture, _| relayed_count(fixture).await).await;
    with_postgres(relayed_count).await;
}

async fn relayed_count(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    for name in ["First", "Second"] {
        let request = super::submit(&state, &fixture.person, name)
            .await
            .unwrap()
            .person_request;
        decline(&state, &agent, SPACE, &request.details.id).await;
    }
    let hidden = super::super::helpers::mk_space(&state, &fixture.person, "private").await;
    fixture.join_agent(&agent, &hidden).await;
    let request = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.person,
                PersonRequestSource::Space(&hidden),
                PersonRequestContent::Create {
                    entry: lorebay_core::NewKnowledgeEntry::new(
                        "Private".into(),
                        None,
                        "Summary".into(),
                        "Text".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    decline(&state, &agent, &hidden, &request.details.id).await;
    let hidden_id = super::super::helpers::space_uuid(&state, &fixture.person, &hidden).await;
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_request",
            space_id: Some(hidden_id.to_string()),
        })),
        ..Gates::default()
    });
    let page = lorebay_core::list_relayed_decisions(
        &state,
        &fixture.person,
        PageOptions {
            page_size: 1,
            cursor: None,
        },
        WaitingRequestFilters::default(),
    )
    .await
    .unwrap();
    assert_eq!(page.total, 2);
    assert!(page.next_cursor.is_some());
    assert_ne!(
        page.items[0].expect_full().request.as_ref().unwrap().id,
        request.details.id
    );
}

#[tokio::test]
async fn list_relayed_decisions_refuses_space_from_other_namespace() {
    with_sqlite(async |fixture, _| foreign_relay_space(fixture).await).await;
    with_postgres(foreign_relay_space).await;
}

async fn foreign_relay_space(fixture: &Fixture) {
    let (state, _) = setup(fixture).await;
    let other = Caller {
        tenant_id: super::super::helpers::SECOND_TENANT_ID.into(),
        person_id: Uuid::now_v7().to_string(),
        ..fixture.person.clone()
    };
    super::super::helpers::spawn_tenant(state.clone(), other.clone())
        .await
        .unwrap()
        .unwrap();
    state
        .run_write(async |write| {
            lorebay_core::add_person(
                write,
                &other.tenant_id,
                other.tenant_kind,
                &other.person_id,
                lorebay_core::PersonDetails::new("bob".to_owned(), "Bob".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let foreign = super::super::helpers::space_uuid(&state, &fixture.person, SPACE).await;
    let error = lorebay_core::list_relayed_decisions(
        &state,
        &other,
        PageOptions {
            page_size: 1,
            cursor: None,
        },
        WaitingRequestFilters {
            space: Some(foreign.to_string()),
            ..Default::default()
        },
    )
    .await
    .unwrap_err();
    assert!(matches!(error, PersonRequestError::NotFound));
}

#[tokio::test]
async fn list_relayed_decisions_conceals_shared_channel_cursor() {
    with_sqlite(async |fixture, _| {
        shared_relay_cursor(fixture, shared_channel_state(fixture)).await
    })
    .await;
    with_postgres(async |fixture| {
        shared_relay_cursor(fixture, shared_channel_state(fixture)).await
    })
    .await;
}

async fn shared_relay_cursor(fixture: &Fixture, state: LibraryState) {
    let (writer, agent) = setup(fixture).await;
    record_two_relays(fixture, &writer, &agent).await;
    assert_shared_relay_cursor(&state, &agent).await;
}

async fn record_two_relays(fixture: &Fixture, writer: &LibraryState, agent: &Caller) {
    for name in ["First", "Second"] {
        let request = super::submit(writer, &fixture.person, name)
            .await
            .unwrap()
            .person_request;
        decline(writer, agent, SPACE, &request.details.id).await;
    }
}

async fn assert_shared_relay_cursor(state: &LibraryState, agent: &Caller) {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};

    let filters = WaitingRequestFilters::default();
    let page = lorebay_core::list_relayed_decisions(
        state,
        agent,
        PageOptions {
            page_size: 1,
            cursor: None,
        },
        filters.clone(),
    )
    .await
    .unwrap();
    assert!(matches!(
        &page.items[0],
        lorebay_core::RequestRead::Waiting { .. }
    ));
    let cursor = page.next_cursor.unwrap();
    let wire = String::from_utf8(URL_SAFE_NO_PAD.decode(&cursor).unwrap()).unwrap();
    assert_eq!(
        wire.lines().nth(2),
        Some("00000000-0000-0000-0000-000000000000")
    );
    assert!(wire.lines().nth(3).is_some_and(
        |key| key.len() == 65 && key.bytes().skip(1).all(|byte| byte.is_ascii_hexdigit())
    ));
    let next = lorebay_core::list_relayed_decisions(
        state,
        agent,
        PageOptions {
            page_size: 1,
            cursor: Some(cursor),
        },
        filters,
    )
    .await
    .unwrap();
    assert_ne!(
        serde_json::to_value(page.items).unwrap(),
        serde_json::to_value(next.items).unwrap()
    );
}

#[tokio::test]
async fn list_relayed_decisions_conceals_unattended_sign_ins() {
    with_sqlite(async |fixture, _| unattended_relay_cursor(fixture).await).await;
    with_postgres(unattended_relay_cursor).await;
}

async fn unattended_relay_cursor(fixture: &Fixture) {
    let (writer, agent) = setup(fixture).await;
    let resolver = Arc::new(TestCallerResolver::default());
    let sign_in = Uuid::now_v7().to_string();
    resolver.set_relay_sign_in(
        &sign_in,
        RelaySignIn {
            unattended: true,
            ..relay_sign_in(false)
        },
    );
    let state = fixture.state_with(Gates {
        caller: Some(resolver),
        ..Gates::default()
    });
    record_two_relays(fixture, &writer, &agent).await;
    let run = Caller {
        agent_sign_in_id: Some(sign_in),
        ..agent
    };
    assert_shared_relay_cursor(&state, &run).await;
}

#[tokio::test]
async fn list_relayed_decisions_keeps_total_on_continuation() {
    with_sqlite(async |fixture, _| relayed_continuation(fixture).await).await;
    with_postgres(relayed_continuation).await;
}

async fn relayed_continuation(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    for name in ["First", "Second"] {
        let request = super::submit(&state, &fixture.person, name)
            .await
            .unwrap()
            .person_request;
        decline(&state, &agent, SPACE, &request.details.id).await;
    }
    let mut options = PageOptions {
        page_size: 1,
        cursor: None,
    };
    let filters = WaitingRequestFilters::default();
    let first = lorebay_core::list_relayed_decisions(
        &state,
        &fixture.person,
        options.clone(),
        filters.clone(),
    )
    .await
    .unwrap();
    options.cursor = first.next_cursor.clone();
    assert!(options.cursor.is_some());
    let second = lorebay_core::list_relayed_decisions(&state, &fixture.person, options, filters)
        .await
        .unwrap();
    assert_eq!(second.total, 2);
    assert!(second.next_cursor.is_none());
    assert_ne!(
        serde_json::to_value(first.items).unwrap(),
        serde_json::to_value(second.items).unwrap()
    );
}

#[tokio::test]
async fn list_relayed_decisions_omits_short_link_to_removed_knowledge() {
    with_sqlite(async |fixture, _| removed_relay_target(fixture).await).await;
    with_postgres(removed_relay_target).await;
}

async fn removed_relay_target(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &fixture.person, "Guide")
        .await
        .unwrap()
        .person_request;
    let approved = relay_approval(&state, &agent, &pending, 0).await;
    let entry = &approved.details.proposals[0].target.id;
    state
        .run_write(async |write| {
            let target = KnowledgeTarget::from_reference(entry.clone()).unwrap();
            let target = VersionedKnowledgeTarget::new(target, 1).unwrap();
            delete_knowledge_entry(write, &fixture.person, SPACE, target).await
        })
        .await
        .unwrap();
    let page = lorebay_core::list_relayed_decisions(
        &state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        WaitingRequestFilters::default(),
    )
    .await
    .unwrap();
    let target = page.items[0].expect_full().target.as_ref().unwrap();
    assert_eq!(&target.id, entry);
    assert!(target.short_link.is_none());
}

#[tokio::test]
async fn list_relayed_decisions_omits_agent_link_to_unpublished_knowledge() {
    with_sqlite(async |fixture, _| unpublished_relay_target(fixture).await).await;
    with_postgres(unpublished_relay_target).await;
}

async fn unpublished_relay_target(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &fixture.person, "Guide")
        .await
        .unwrap()
        .person_request;
    decline(&state, &agent, SPACE, &pending.details.id).await;
    let relay = decision(fixture, &pending.details.id).await;
    void(&state, &fixture.person, &pending.details.id, relay).await;
    for (reader, link_available) in [(&agent, false), (&fixture.person, true)] {
        let page = lorebay_core::list_relayed_decisions(
            &state,
            reader,
            PageOptions::new(None, None, PageSizes::default()).unwrap(),
            WaitingRequestFilters::default(),
        )
        .await
        .unwrap();
        let target = page.items[0].expect_full().target.as_ref().unwrap();
        assert_eq!(target.id, pending.details.proposals[0].target.id);
        assert_eq!(target.short_link.is_some(), link_available);
    }
}

#[tokio::test]
async fn list_relayed_decisions_keeps_taken_back_option_label() {
    with_sqlite(async |fixture, _| taken_back_option_label(fixture).await).await;
    with_postgres(taken_back_option_label).await;
}

async fn taken_back_option_label(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let asked = questions::question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question": "Which route?", "options": [{"label": "East"}, {"label": "West"}]}),
    )
    .await
    .unwrap();
    let details = asked.request.details;
    let words = serde_json::to_value(details.words).unwrap();
    let answer = RequestAnswer {
        option: Some(words["options"][0]["id"].as_str().unwrap().into()),
        quote: Some("Go east.".into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |write| answer_request(write, &agent, SPACE, &details.id, answer).await)
        .await
        .unwrap();
    let relay = decision(fixture, &details.id).await;
    void(&state, &fixture.person, &details.id, relay).await;

    let page = lorebay_core::list_relayed_decisions(
        &state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        WaitingRequestFilters::default(),
    )
    .await
    .unwrap();
    let item = page.items[0].expect_full();
    assert_eq!(item.id, relay);
    assert_eq!(item.outcome, "East");
}

pub(super) async fn setup(fixture: &Fixture) -> (LibraryState, Caller) {
    fixture.space().await;
    relay_state(fixture, Gates::default())
}

pub(crate) fn relay_state(fixture: &Fixture, gates: Gates) -> (LibraryState, Caller) {
    relay_state_with(fixture, gates, false)
}

fn relay_state_with(fixture: &Fixture, mut gates: Gates, posts: bool) -> (LibraryState, Caller) {
    let resolver = Arc::new(TestCallerResolver::default());
    let id = Uuid::now_v7().to_string();
    resolver.set_relay_sign_in(&id, relay_sign_in(posts));
    gates.caller = Some(resolver);
    gates
        .personal_context_erasure
        .get_or_insert_with(|| fixture.personal_context_erasure.clone());
    let state = fixture.state_with(gates);
    let agent = Caller {
        agent_sign_in_id: Some(id),
        channel: Some(ActorChannel::Mcp),
        ..fixture.agent.clone()
    };
    (state, agent)
}

fn relay_sign_in(posts: bool) -> RelaySignIn {
    RelaySignIn {
        posts,
        unattended: false,
        tool_name: "Juno".into(),
        tool_version: None,
        vendor: RelayVendor {
            code: None,
            name: "Juno".into(),
            strength: "self_described".into(),
        },
    }
}

pub(crate) async fn decline(state: &LibraryState, caller: &Caller, space: &str, request: &str) {
    let current = read_person_request(state, caller, space, request)
        .await
        .unwrap();
    let proposal = &current.details.proposals[0];
    let mut rejection =
        PersonRequestRejection::new(proposal.hash.clone(), None, None, None).unwrap();
    rejection.quote = caller.is_agent().then(|| WORDS.into());
    state
        .run_write(async |write| {
            reject_person_request(write, caller, space, &proposal.id, rejection).await
        })
        .await
        .unwrap();
}

pub(crate) async fn decision(fixture: &Fixture, request: &str) -> Uuid {
    decision_nth(fixture, request, 1).await
}

async fn decision_nth(fixture: &Fixture, request: &str, minimum: usize) -> Uuid {
    let request = Uuid::parse_str(request).unwrap();
    let is_decision = |event: &Event| {
        matches!(
            event.kind.as_str(),
            "request.resolved" | "knowledge.declined"
        ) && event
            .refs
            .record
            .as_ref()
            .is_some_and(|record| record.id == request)
    };
    wait_for_events(&fixture.database, minimum, is_decision)
        .await
        .unwrap()
        .into_iter()
        .rev()
        .find(is_decision)
        .map(|event| serde_json::from_value(event.metadata["decision"].clone()).unwrap())
        .unwrap()
}

pub(crate) async fn void(
    state: &LibraryState,
    caller: &Caller,
    request: &str,
    decision: Uuid,
) -> PersonRequest {
    state
        .run_write(async |write| {
            not_me_request(
                write,
                caller,
                PersonRequestTarget::Id(request),
                NotMeRequestInput {
                    decision: Some(decision.to_string()),
                    quote: None,
                    hold: None,
                    undo: None,
                    held: None,
                    confirm: None,
                    preview: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .request
}

#[tokio::test]
async fn request_decision_refuses_unnamed_agent_before_looking_up_request() {
    with_sqlite(async |fixture, _| unnamed_agent_refused(fixture).await).await;
    with_postgres(unnamed_agent_refused).await;
}

async fn unnamed_agent_refused(fixture: &Fixture) {
    fixture.space().await;
    let body = json!({"question":"Which way?"});
    let asked = questions::question(fixture, &fixture.agent, &fixture.person, body)
        .await
        .unwrap();
    let real = asked.request.details.id.clone();
    let unnamed = Caller {
        agent: None,
        agent_sign_in_id: Some(Uuid::now_v7().to_string()),
        ..fixture.person.clone()
    };
    for id in [real, Uuid::now_v7().to_string()] {
        let input = RequestAnswer {
            text: Some("East".into()),
            quote: Some(WORDS.into()),
            ..RequestAnswer::default()
        };
        let answered = fixture
            .state
            .run_write(async |write| answer_request_in_namespace(write, &unnamed, &id, input).await)
            .await
            .unwrap_err();
        assert_eq!(answered.code(), "agent.not_named");
        let input = serde_json::from_value(json!({"decision":Uuid::now_v7()})).unwrap();
        let voided = fixture
            .state
            .run_write(async |write| {
                not_me_request(write, &unnamed, PersonRequestTarget::Id(&id), input).await
            })
            .await
            .unwrap_err();
        assert_eq!(voided.code(), "agent.not_named");
    }
}

#[tokio::test]
async fn read_not_me_states_hides_direct_question_decision() {
    with_sqlite(async |fixture, _| direct_question_state(fixture).await).await;
    with_postgres(direct_question_state).await;
}

async fn direct_question_state(fixture: &Fixture) {
    fixture.space().await;
    let pending = super::questions::question(
        fixture,
        &fixture.agent,
        &fixture.person,
        json!({"question":"Which way?"}),
    )
    .await
    .unwrap()
    .request;
    super::questions::answer(
        fixture,
        &fixture.person,
        &pending.details.id,
        json!({"text":"East"}),
    )
    .await
    .unwrap();
    let target = target(&pending, decision(fixture, &pending.details.id).await);
    let states = read_not_me_states(
        &fixture.database,
        Uuid::parse_str(&fixture.person.tenant_id).unwrap(),
        Uuid::parse_str(fixture.person.person_id()).unwrap(),
        &[target],
        fixture.state.settings(),
    )
    .await
    .unwrap();
    assert!(
        matches!(states[&target], NotMeRead::Hidden),
        "{:?}",
        states[&target]
    );
}

#[tokio::test]
async fn read_not_me_states_answers_each_exact_decision() {
    with_sqlite(async |fixture, _| exact_states(fixture).await).await;
    with_postgres(exact_states).await;
}

async fn exact_states(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let first = super::submit(&state, &fixture.person, "Available")
        .await
        .unwrap()
        .person_request;
    decline(&state, &agent, SPACE, &first.details.id).await;
    let available = decision(fixture, &first.details.id).await;
    let second = super::submit(&state, &fixture.person, "Voided")
        .await
        .unwrap()
        .person_request;
    decline(&state, &agent, SPACE, &second.details.id).await;
    let voided = decision(fixture, &second.details.id).await;
    void(&state, &fixture.person, &second.details.id, voided).await;
    let own = super::submit(&state, &fixture.person, "Own")
        .await
        .unwrap()
        .person_request;
    decline(&state, &fixture.person, SPACE, &own.details.id).await;
    let own_decision = decision(fixture, &own.details.id).await;
    let inaccessible = inaccessible_decision(fixture, &state).await;
    let targets = [
        target(&first, available),
        target(&second, voided),
        target(&own, own_decision),
        inaccessible,
        target(&first, Uuid::now_v7()),
    ];
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let reader = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let settings = fixture.state.settings();
    let states = read_not_me_states(&fixture.database, tenant, reader, &targets, settings)
        .await
        .unwrap();
    assert_state(&states[&targets[0]], "available", None);
    assert_state(
        &states[&targets[1]],
        "voided",
        Some(fixture.person.person_id()),
    );
    assert!(matches!(states[&targets[2]], NotMeRead::Hidden));
    assert!(matches!(states[&targets[3]], NotMeRead::NotFound));
    assert!(matches!(states[&targets[4]], NotMeRead::NotFound));
    assert_own_decline_refused(&state, &fixture.person, &own, own_decision).await;
    assert_bob_decline_after_void(fixture, (&state, &agent), (&second, voided)).await;
    assert_other_reader(fixture, &first, available).await;
    assert_withdrawn(fixture, &state, &agent).await;
}

async fn assert_bob_decline_after_void(
    fixture: &Fixture,
    (state, agent): (&LibraryState, &Caller),
    (second, voided): (&PersonRequest, Uuid),
) {
    let bob = super::writes::person(fixture, "bob-relay").await.unwrap();
    super::writes::member(fixture, "bob-relay", SpaceRole::Owner)
        .await
        .unwrap();
    let bob_agent = Caller {
        agent_sign_in_id: agent.agent_sign_in_id.clone(),
        channel: Some(ActorChannel::Mcp),
        ..fixture.agent_named(&bob, "Bob relay").await
    };
    decline(state, &bob_agent, SPACE, &second.details.id).await;
    let latest = decision_nth(fixture, &second.details.id, 2).await;
    let targets = [target(second, voided), target(second, latest)];
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let reader = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let settings = fixture.state.settings();
    let states = read_not_me_states(&fixture.database, tenant, reader, &targets, settings)
        .await
        .unwrap();
    assert_state(
        &states[&targets[0]],
        "voided",
        Some(fixture.person.person_id()),
    );
    let bob_reader = Uuid::parse_str(bob.person_id()).unwrap();
    let bob_states = read_not_me_states(&fixture.database, tenant, bob_reader, &targets, settings)
        .await
        .unwrap();
    assert_state(&bob_states[&targets[1]], "available", None);
}

async fn assert_own_decline_refused(
    state: &LibraryState,
    caller: &Caller,
    own: &PersonRequest,
    own_decision: Uuid,
) {
    let error = state
        .run_write(async |write| {
            not_me_request(
                write,
                caller,
                PersonRequestTarget::Id(&own.details.id),
                NotMeRequestInput {
                    decision: Some(own_decision.to_string()),
                    quote: None,
                    hold: None,
                    undo: None,
                    held: None,
                    confirm: None,
                    preview: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
}

async fn inaccessible_decision(fixture: &Fixture, state: &LibraryState) -> DecisionTarget {
    let dana = super::writes::person(fixture, "hidden-owner")
        .await
        .unwrap();
    state
        .run_write(async |write| super::super::helpers::new_space(write, &dana, "hidden").await)
        .await
        .unwrap();
    let pending = state
        .run_write(async |write| {
            lorebay_core::submit_person_request(
                write,
                &dana,
                lorebay_core::PersonRequestSource::Space("hidden"),
                lorebay_core::PersonRequestContent::Create {
                    entry: lorebay_core::NewKnowledgeEntry::new(
                        "Hidden".into(),
                        None,
                        "Summary".into(),
                        "Body".into(),
                    )
                    .unwrap(),
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    decline(state, &dana, "hidden", &pending.details.id).await;
    target(&pending, decision(fixture, &pending.details.id).await)
}

fn target(request: &PersonRequest, decision_id: Uuid) -> DecisionTarget {
    DecisionTarget::Request {
        request_id: Uuid::parse_str(&request.details.id).unwrap(),
        decision_id,
    }
}

fn assert_state(state: &NotMeRead, expected: &str, by: Option<&str>) {
    let observed = match state {
        NotMeRead::State(state) => Some((
            state.state.as_str(),
            state.voided_by.as_ref().map(|person| person.id.as_str()),
        )),
        _ => None,
    };
    assert_eq!(observed, Some((expected, by)));
}

async fn assert_other_reader(fixture: &Fixture, request: &PersonRequest, decision: Uuid) {
    let dana = super::writes::person(fixture, "dana").await.unwrap();
    let tenant = Uuid::parse_str(&dana.tenant_id).unwrap();
    let reader = Uuid::parse_str(dana.person_id()).unwrap();
    let target = target(request, decision);
    let settings = fixture.state.settings();
    let states = read_not_me_states(&fixture.database, tenant, reader, &[target], settings)
        .await
        .unwrap();
    assert!(matches!(states[&target], NotMeRead::NotFound));
    super::writes::member(fixture, "dana", SpaceRole::Owner)
        .await
        .unwrap();
    let states = read_not_me_states(&fixture.database, tenant, reader, &[target], settings)
        .await
        .unwrap();
    assert!(matches!(states[&target], NotMeRead::Hidden));
}

async fn assert_withdrawn(fixture: &Fixture, state: &LibraryState, agent: &Caller) {
    let task = fixture.task("Batch task").await;
    let batch = state
        .run_write(async |write| {
            lorebay_core::submit_person_requests(
                write,
                agent,
                lorebay_core::PersonRequestSource::Task(super::super::helpers::target(&task)),
                vec![
                    super::writes::create("Batch first").unwrap(),
                    super::writes::create("Still pending").unwrap(),
                ],
            )
            .await
        })
        .await
        .unwrap();
    let request = &batch[0].person_request;
    decline(state, agent, SPACE, &request.details.id).await;
    let decision = decision(fixture, &request.details.id).await;
    state
        .run_write(async |write| {
            withdraw_person_request(
                write,
                agent,
                PersonRequestTarget::Id(&request.details.id),
                None,
            )
            .await
        })
        .await
        .unwrap();
    let target = target(request, decision);
    let states = read_not_me_states(
        &fixture.database,
        Uuid::parse_str(&fixture.person.tenant_id).unwrap(),
        Uuid::parse_str(fixture.person.person_id()).unwrap(),
        &[target],
        fixture.state.settings(),
    )
    .await
    .unwrap();
    assert!(matches!(states[&target], NotMeRead::Hidden));
    let error = state
        .run_write(async |write| {
            not_me_request(
                write,
                &fixture.person,
                PersonRequestTarget::Id(&request.details.id),
                serde_json::from_value(json!({ "decision": decision.to_string() })).unwrap(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "person_request.not_found");
}

#[tokio::test]
async fn read_not_me_states_answers_knowledge_targets() {
    with_sqlite(async |fixture, _| knowledge_states(fixture).await).await;
    with_postgres(knowledge_states).await;
}

async fn approval_batch(fixture: &Fixture, state: &LibraryState) -> (PersonRequest, Caller) {
    let harbor = fixture.agent_named(&fixture.person, "Harbor").await;
    let request = state
        .run_write(async |write| {
            lorebay_core::submit_person_requests(
                write,
                &harbor,
                lorebay_core::PersonRequestSource::Space(SPACE),
                vec![
                    super::writes::create("Relayed entry").unwrap(),
                    super::writes::create("Direct entry").unwrap(),
                ],
            )
            .await
        })
        .await
        .unwrap()
        .remove(0)
        .person_request;
    (request, harbor)
}

pub(crate) async fn relay_approval(
    state: &LibraryState,
    caller: &Caller,
    pending: &PersonRequest,
    index: usize,
) -> PersonRequest {
    let proposal = &pending.details.proposals[index];
    let outcome = state
        .run_write(async |write| {
            lorebay_core::approve_person_request(
                write,
                caller,
                SPACE,
                &proposal.id,
                (
                    proposal.hash.clone(),
                    caller
                        .is_agent()
                        .then(|| "Please approve this change.".to_owned()),
                ),
            )
            .await
        })
        .await
        .unwrap();
    match outcome {
        lorebay_core::ApprovePersonRequestOutcome::Done { request, .. } => Some(*request),
        _ => None,
    }
    .unwrap()
}

pub(crate) async fn take_back_approval(
    state: &LibraryState,
    caller: &Caller,
    entry: &str,
    version: i64,
) -> lorebay_core::KnowledgeTakenBack {
    state
        .run_write(async |write| {
            lorebay_core::not_me_knowledge(
                write,
                caller,
                SPACE,
                lorebay_core::KnowledgeTarget::from_reference(entry.to_owned()).unwrap(),
                lorebay_core::NotMeKnowledgeInput {
                    version: Some(version),
                    mark: None,
                    confirm: true,
                    quote: None,
                    preview: None,
                },
            )
            .await
        })
        .await
        .unwrap()
}

async fn approval_decision(fixture: &Fixture, pending: &PersonRequest) -> Uuid {
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "knowledge.approved"
            && event.metadata["request"] == pending.details.id
            && event.metadata["relayed"] == true
    })
    .await
    .unwrap()
    .into_iter()
    .find(|event| {
        event.kind == "knowledge.approved"
            && event.metadata["request"] == pending.details.id
            && event.metadata["relayed"] == true
    })
    .map(|event| serde_json::from_value(event.metadata["decision"].clone()).unwrap())
    .unwrap()
}

async fn knowledge_states(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let (pending, _) = approval_batch(fixture, &state).await;
    relay_approval(&state, &agent, &pending, 0).await;
    relay_approval(&state, &fixture.person, &pending, 1).await;
    let available = approval_decision(fixture, &pending).await;
    let voided = super::submit(&state, &fixture.person, "Voided approval")
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &agent, &voided, 0).await;
    let voided_entry = voided.details.proposals[0].target.id.as_str();
    take_back_approval(&state, &fixture.person, voided_entry, 1).await;
    let first_entry = Uuid::parse_str(&pending.details.proposals[0].target.id).unwrap();
    let direct_entry = Uuid::parse_str(&pending.details.proposals[1].target.id).unwrap();
    let targets = [
        DecisionTarget::Knowledge {
            entry_id: first_entry,
            version: 1,
        },
        target(&pending, available),
        DecisionTarget::Knowledge {
            entry_id: Uuid::parse_str(voided_entry).unwrap(),
            version: 1,
        },
        DecisionTarget::Knowledge {
            entry_id: direct_entry,
            version: 1,
        },
        DecisionTarget::Knowledge {
            entry_id: first_entry,
            version: 99,
        },
        inaccessible_knowledge(fixture, &state).await,
    ];
    let tenant = Uuid::parse_str(&fixture.person.tenant_id).unwrap();
    let reader = Uuid::parse_str(fixture.person.person_id()).unwrap();
    let settings = fixture.state.settings();
    let states = read_not_me_states(&fixture.database, tenant, reader, &targets, settings)
        .await
        .unwrap();
    assert_knowledge_states(&states, &targets, fixture.person.person_id());
    let dana = super::writes::person(fixture, "dana").await.unwrap();
    super::writes::member(fixture, "dana", SpaceRole::Owner)
        .await
        .unwrap();
    let states = read_not_me_states(
        &fixture.database,
        tenant,
        Uuid::parse_str(dana.person_id()).unwrap(),
        &targets[..1],
        settings,
    )
    .await
    .unwrap();
    assert!(matches!(states[&targets[0]], NotMeRead::Hidden));
}

async fn inaccessible_knowledge(fixture: &Fixture, state: &LibraryState) -> DecisionTarget {
    let dana = super::writes::person(fixture, "hidden-owner")
        .await
        .unwrap();
    state
        .run_write(async |write| super::super::helpers::new_space(write, &dana, "hidden").await)
        .await
        .unwrap();
    let input = lorebay_core::NewKnowledgeEntry::new(
        "Hidden".into(),
        None,
        "Summary".into(),
        "Body".into(),
    )
    .unwrap();
    let entry = state
        .run_write(async |write| {
            lorebay_core::create_knowledge_entry(write, &dana, "hidden", input).await
        })
        .await
        .unwrap();
    let entry = match entry {
        lorebay_core::KnowledgeWriteOutcome::Direct(entry) => Some(entry),
        _ => None,
    }
    .unwrap();
    DecisionTarget::Knowledge {
        entry_id: Uuid::parse_str(&entry.entry.id).unwrap(),
        version: 1,
    }
}

#[tokio::test]
async fn feed_credits_relayed_knowledge_approval_to_person() {
    with_sqlite(async |fixture, _| assert_feed_approval_actor(fixture).await).await;
    with_postgres(assert_feed_approval_actor).await;
}

async fn assert_feed_approval_actor(fixture: &Fixture) {
    use lorebay_core::{FeedFilters, FeedPosition, list_feed};

    let (state, agent) = setup(fixture).await;
    fixture.join_agent(&agent, SPACE).await;
    let pending = super::submit(&state, &fixture.person, "Release checklist")
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &agent, &pending, 0).await;
    let entry = pending.details.proposals[0]
        .target
        .id
        .parse::<Uuid>()
        .unwrap();
    index_feed(fixture, 1, |record| record.id == entry).await;
    let feed = list_feed(
        &state,
        &fixture.person,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let line = feed
        .items
        .iter()
        .flat_map(|card| &card.lines)
        .find(|line| line.counts.contains_key("knowledge_approved"))
        .unwrap();
    let actor = line.actor.as_ref().unwrap();
    assert_eq!(actor.kind, "person");
    assert_eq!(actor.id.to_string(), fixture.person.person_id());
    assert!(line.text.contains(", relayed by "), "{}", line.text);
}

#[tokio::test]
async fn answers_feed_respects_knowledge_history_policy() {
    with_sqlite(async |fixture, _| assert_answers_history_policy(fixture).await).await;
    with_postgres(assert_answers_history_policy).await;
}

async fn assert_answers_history_policy(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &fixture.person, "Original title")
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &agent, &pending, 0).await;
    let entry = pending.details.proposals[0].target.id.clone();
    let target =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(entry).unwrap(), 1).unwrap();
    let rename = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Set("Current title".into()),
        None,
        None,
        None,
    )
    .unwrap();
    state
        .run_write(async |write| {
            lorebay_core::change_knowledge_entry(write, &fixture.person, SPACE, target, rename)
                .await
        })
        .await
        .unwrap();
    let allowed = answer_feed_words(fixture, &state, &fixture.person, &pending.details.id, 1).await;
    assert!(
        allowed
            .iter()
            .any(|line| line.starts_with("Approved Original title")),
        "{allowed:?}"
    );
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_knowledge_history",
            space_id: None,
        })),
        ..Gates::default()
    });
    let lines = feed_lines(fixture, &denied, "answers").await;
    assert!(
        lines
            .iter()
            .any(|line| line.kind == "answer"
                && line.text.starts_with("Approved a Knowledge proposal")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .all(|line| !line.text.contains("Original title"))
    );
    assert_erased_answer_title(fixture, &state, &pending.details.id).await;
}

async fn assert_erased_answer_title(fixture: &Fixture, state: &LibraryState, request: &str) {
    use lorebay_storage::{ErasureCause, Scope, ScopeKind};

    let approved =
        |event: &Event| event.kind == "knowledge.approved" && event.metadata["request"] == request;
    let events = wait_for_events(&fixture.database, 1, approved)
        .await
        .unwrap();
    let event = events.iter().find(|event| approved(event)).unwrap();
    let id = serde_json::from_value(event.metadata["version_id"].clone()).unwrap();
    mark(
        fixture,
        event,
        Scope {
            kind: ScopeKind::Version,
            id,
        },
        ErasureCause::Removal,
    )
    .await;
    let lines = feed_lines(fixture, state, "answers").await;
    assert!(
        lines
            .iter()
            .any(|line| line.kind == "answer"
                && line.text.starts_with("Approved a Knowledge proposal")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .all(|line| !line.text.contains("Original title"))
    );
}

#[tokio::test]
async fn knowledge_feed_marks_taken_back_relayed_removal() {
    with_sqlite(async |fixture, _| assert_taken_back_removal(fixture).await).await;
    with_postgres(assert_taken_back_removal).await;
}

async fn assert_taken_back_removal(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let create = super::submit(&state, &fixture.person, "Retired guide")
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &fixture.person, &create, 0).await;
    let entry = &create.details.proposals[0].target.id;
    let target =
        VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(entry.clone()).unwrap(), 1)
            .unwrap();
    let proposer = fixture.agent_named(&fixture.person, "Harbor").await;
    let remove = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &proposer,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Delete {
                    target,
                    rationale: Some("The replacement guide is available.".into()),
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &agent, &remove, 0).await;
    take_back_approval(&state, &fixture.person, entry, 2).await;
    let entry = entry.parse::<Uuid>().unwrap();
    index_feed(fixture, 4, |record| record.id == entry).await;

    let lines = feed_lines(fixture, &state, "knowledge").await;
    let line = lines
        .iter()
        .find(|line| {
            line.counts.contains_key("knowledge_removed") && line.text.starts_with("Removed ")
        })
        .unwrap();
    assert!(
        line.text.starts_with("Removed Retired guide, relayed by "),
        "{line:?}"
    );
    assert!(line.text.contains("taken back by"), "{line:?}");
    assert_eq!(
        line.actor.as_ref().unwrap().id.to_string(),
        fixture.person.person_id()
    );
}

async fn feed_lines(
    fixture: &Fixture,
    state: &LibraryState,
    kind: &str,
) -> Vec<lorebay_core::FeedLine> {
    use lorebay_core::{FeedFilters, FeedPosition, list_feed};

    let filters = FeedFilters {
        kinds: [kind.to_owned()].into(),
        ..FeedFilters::default()
    };
    list_feed(
        state,
        &fixture.person,
        "team",
        filters,
        FeedPosition::default(),
    )
    .await
    .unwrap()
    .items
    .iter()
    .flat_map(|card| flat_lines(&card.lines))
    .cloned()
    .collect()
}

#[tokio::test]
async fn taken_back_approval_marks_reopened_proposal_and_approval_notice() {
    with_sqlite(async |fixture, _| assert_taken_back_approval_notice(fixture).await).await;
    with_postgres(assert_taken_back_approval_notice).await;
}

async fn assert_taken_back_approval_notice(fixture: &Fixture) {
    use lorebay_core::{
        NotificationObjectKind, NotificationReadCandidate, NotificationReadDecision, ProposalFacts,
        read_notifications_in,
    };
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &fixture.person, "Review checklist")
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &agent, &pending, 0).await;
    let entry = &pending.details.proposals[0].target.id;
    let taken_back = take_back_approval(&state, &fixture.person, entry, 1).await;
    let proposal = &taken_back
        .request
        .as_ref()
        .unwrap()
        .expect_full()
        .details
        .proposals[0];
    assert_eq!(proposal.status, PersonRequestStatus::Pending);
    assert!(proposal.taken_back_by.is_some());
    let approved = |event: &Event| {
        event.kind == "knowledge.approved" && event.metadata["request"] == pending.details.id
    };
    let events = wait_for_events(&fixture.database, 1, approved)
        .await
        .unwrap();
    let event = events.iter().find(|event| approved(event)).unwrap();
    let candidates = [NotificationReadCandidate::builder()
        .id(event.id)
        .agent_id(None)
        .event_id(Some(event.id))
        .kind(NotificationObjectKind::Notice)
        .refs(vec![("knowledge".into(), entry.parse::<Uuid>().unwrap())])
        .space_id(event.refs.space_id)
        .type_key(event.kind.clone())
        .build()];
    let decisions = read_notifications_in(
        &fixture.database,
        event.tenant_id,
        Some(fixture.person.person_id().parse::<Uuid>().unwrap()),
        &candidates,
    )
    .await
    .unwrap();
    assert!(matches!(
        decisions.get(&event.id),
        Some(NotificationReadDecision::Ready {
            proposal: Some(ProposalFacts::TakenBack),
            ..
        })
    ));
}

#[tokio::test]
async fn taking_back_attachment_approval_compacts_the_remaining_pin() {
    with_sqlite(async |fixture, _| assert_reopened_attachment_unpins(fixture).await).await;
    with_postgres(assert_reopened_attachment_unpins).await;
}

async fn assert_reopened_attachment_unpins(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    fixture.join_agent(&agent, SPACE).await;
    let owner = &fixture.person;
    let entry = create(&state, owner, "Guide", "Summary", "Details")
        .await
        .unwrap();
    let (file, pending) = propose_attachment(fixture, &entry.id).await;
    relay_approval(&state, &agent, &pending.person_request, 0).await;
    for key in [&file.key, &entry.key] {
        state
            .run_write(async |write| add_pin(write, owner, SPACE, (key, None), None).await)
            .await
            .unwrap();
    }
    let entry_id = entry.id.parse().unwrap();
    assert_eq!(
        pin_targets(fixture).await,
        vec![(1, file.id.parse().unwrap()), (2, entry_id)]
    );
    take_back_approval(&state, owner, &entry.id, 2).await;
    assert_eq!(pin_targets(fixture).await, vec![(1, entry_id)]);
}

async fn propose_attachment(
    fixture: &Fixture,
    entry: &str,
) -> (KnowledgeProposalEntryFile, Box<SubmittedPersonRequest>) {
    let editor = writes::person(fixture, "editor").await.unwrap();
    writes::member(fixture, "editor", SpaceRole::Contributor)
        .await
        .unwrap();
    let attachment = attach_using_streams(fixture, &fixture.streams, editor, (entry, 1)).await;
    let pending = match attachment.outcome {
        KnowledgeWriteOutcome::Proposed(pending) => Some(pending),
        KnowledgeWriteOutcome::Direct(_) => None,
    }
    .unwrap();
    (attachment.file.unwrap(), pending)
}

#[tokio::test]
async fn removal_approval_refuses_when_attachment_returns_to_waiting() {
    with_sqlite(async |fixture, _| waiting_attachment_survives_removal(fixture).await).await;
    with_postgres(waiting_attachment_survives_removal).await;
}

async fn waiting_attachment_survives_removal(fixture: &Fixture) {
    let (state, agent) = setup_attachment_relay(fixture).await;
    fixture.join_agent(&agent, SPACE).await;
    let owner = &browser(&fixture.person);
    let entry = create(&state, owner, "Guide", "Summary", "Details")
        .await
        .unwrap();
    let (file, attachment) = propose_attachment(fixture, &entry.id).await;
    relay_approval(&state, &agent, &attachment.person_request, 0).await;
    let target = KnowledgeTarget::from_reference(entry.id.clone()).unwrap();
    let removal = propose_attachment_removal(fixture, &state, target.clone()).await;
    let reopened = take_back_approval(&state, owner, &entry.id, 2).await;
    assert_removal_is_outdated(&state, owner, &removal.person_request.details.id).await;

    let detail = read_space_file_detail(
        &state,
        owner,
        FileAt {
            space: SPACE,
            file: &file.id,
        },
        None,
    )
    .await
    .unwrap();
    assert!(matches!(detail, FileDetailBody::Live(detail)
        if detail.attached_to.as_ref().is_some_and(|attachment| attachment.kind == AttachmentKind::Proposal)));
    relay_approval(
        &state,
        owner,
        reopened.request.as_ref().unwrap().expect_full(),
        0,
    )
    .await;
    let published = read_knowledge_entry(&state, owner, SPACE, target)
        .await
        .unwrap();
    assert_eq!(
        published.files.first().map(|file| file.id.to_string()),
        Some(file.id)
    );
}

async fn setup_attachment_relay(fixture: &Fixture) -> (LibraryState, Caller) {
    fixture.space().await;
    fixture.personal_context_erasure.attach_journal(
        fixture.runtime.clone(),
        Arc::new(JournalingBlobStore::default()),
    );
    relay_state(
        fixture,
        Gates {
            personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
            ..Gates::default()
        },
    )
}

async fn assert_removal_is_outdated(state: &LibraryState, owner: &Caller, request: &str) {
    let removal = read_person_request(state, owner, SPACE, request)
        .await
        .unwrap();
    let child = &removal.details.proposals[0];
    let approval = state
        .run_write(async |write| {
            approve_person_request(write, owner, SPACE, &child.id, (child.hash.clone(), None)).await
        })
        .await;
    assert!(
        matches!(
            approval,
            Err(PersonRequestError::Outdated {
                written_for: Some(2)
            })
        ),
        "{approval:?}"
    );
    assert_eq!(child.outdated, Some(true));
}

async fn propose_attachment_removal(
    fixture: &Fixture,
    state: &LibraryState,
    target: KnowledgeTarget,
) -> Box<SubmittedPersonRequest> {
    let remover = writes::person(fixture, "remover").await.unwrap();
    writes::member(fixture, "remover", SpaceRole::Contributor)
        .await
        .unwrap();
    let changes =
        KnowledgeChanges::edit_with_files(DisplayNameChange::Keep, None, None, Some(vec![]))
            .unwrap();
    let target = VersionedKnowledgeTarget::new(target, 2).unwrap();
    let outcome = state
        .run_write(async |write| {
            change_knowledge_entry(write, &remover, SPACE, target, changes).await
        })
        .await
        .unwrap();
    match outcome {
        KnowledgeWriteOutcome::Proposed(pending) => Some(pending),
        KnowledgeWriteOutcome::Direct(_) => None,
    }
    .unwrap()
}

#[tokio::test]
async fn relayed_approval_records_moment_and_not_me_records_taken_back() {
    with_sqlite(async |fixture, _| approval_events(fixture).await).await;
    with_postgres(approval_events).await;
}

async fn approval_events(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &fixture.person, "Relayed create")
        .await
        .unwrap()
        .person_request;
    relay_approval(&state, &agent, &pending, 0).await;
    let decision = approval_decision(fixture, &pending).await;
    take_back_approval(
        &state,
        &fixture.person,
        &pending.details.proposals[0].target.id,
        1,
    )
    .await;
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "knowledge.taken_back"
    })
    .await
    .unwrap();
    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    let approved = events
        .iter()
        .find(|event| event.kind == "knowledge.approved")
        .unwrap();
    assert_eq!(approved.metadata["relayed"], true);
    let resolved = events
        .iter()
        .find(|event| {
            event.kind == "request.resolved" && event.metadata["decision"] == json!(decision)
        })
        .unwrap();
    assert_eq!(
        resolved.recipients,
        vec![Uuid::parse_str(fixture.person.person_id()).unwrap()]
    );
    let restored = events
        .iter()
        .find(|event| event.kind == "knowledge.taken_back")
        .unwrap();
    assert_eq!(restored.metadata["decision"], json!(decision));
    assert_eq!(restored.metadata["version"], 1);
    assert_eq!(restored.metadata["restored_version"], 2);
    assert!(events.iter().all(|event| {
        !serde_json::to_string(event)
            .unwrap()
            .contains("Please approve this change.")
    }));
    assert_dismissal_events(fixture, &state, &agent).await;
}

async fn assert_dismissal_events(fixture: &Fixture, state: &LibraryState, agent: &Caller) {
    let reversal = reversing_approval(fixture, state, agent).await;
    let reversal_request = reversal.request.as_ref().unwrap().expect_full();
    assert_eq!(reversal_request.details.proposals[0].new_summary, None);
    let request_id = &reversal_request.details.id;
    let outsider = writes::person(fixture, "outsider").await.unwrap();
    let error = state
        .run_write(async |write| {
            withdraw_person_request(write, &outsider, PersonRequestTarget::Id(request_id), None)
                .await
        })
        .await
        .unwrap_err();
    assert!(matches!(error, PersonRequestError::NotFound), "{error}");
    state
        .run_write(async |write| {
            lorebay_core::dismiss_person_request(
                write,
                &fixture.person,
                SPACE,
                &reversal_request.details.proposals[0].id,
            )
            .await
        })
        .await
        .unwrap();
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == *request_id)
    })
    .await
    .unwrap();
    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    let kinds: Vec<_> = events
        .iter()
        .filter(|event| {
            event
                .metadata
                .get("request")
                .is_some_and(|request| request == request_id)
                || event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id.to_string() == *request_id)
        })
        .map(|event| event.kind.as_str())
        .collect();
    assert_eq!(
        kinds,
        vec!["request.created", "knowledge.dismissed", "request.resolved"]
    );
}

fn assert_knowledge_states(
    states: &HashMap<DecisionTarget, NotMeRead>,
    targets: &[DecisionTarget],
    person: &str,
) {
    assert_state(&states[&targets[0]], "available", None);
    let state = match &states[&targets[0]] {
        NotMeRead::State(state) => Some(state),
        _ => None,
    }
    .unwrap();
    let (entry_id, version) = match targets[0] {
        DecisionTarget::Knowledge { entry_id, version } => Some((entry_id, version)),
        DecisionTarget::Request { .. }
        | DecisionTarget::KnowledgeMark { .. }
        | DecisionTarget::Task { .. } => None,
    }
    .unwrap();
    assert_eq!(state.operation, "not_me_knowledge");
    assert_eq!(state.entry.as_ref().unwrap().id, entry_id.to_string());
    assert_eq!(state.entry.as_ref().unwrap().key, "K-1");
    assert_eq!(state.version, Some(version));
    assert_eq!(
        json!(match &states[&targets[0]] {
            NotMeRead::State(s) => Some(s),
            _ => None,
        }),
        json!(match &states[&targets[1]] {
            NotMeRead::State(s) => Some(s),
            _ => None,
        })
    );
    assert_state(&states[&targets[2]], "voided", Some(person));
    assert!(matches!(states[&targets[3]], NotMeRead::Hidden));
    assert!(matches!(states[&targets[4]], NotMeRead::NotFound));
    assert!(matches!(states[&targets[5]], NotMeRead::NotFound));
}

async fn reversing_approval(
    fixture: &Fixture,
    state: &LibraryState,
    agent: &Caller,
) -> lorebay_core::KnowledgeTakenBack {
    fixture.join_agent(agent, SPACE).await;
    let entry = create(
        state,
        &fixture.person,
        "Reversing attachment",
        "Summary",
        "Body",
    )
    .await
    .unwrap();
    let (_, pending) = propose_attachment(fixture, &entry.id).await;
    relay_approval(state, agent, &pending.person_request, 0).await;
    edit_approved_entry(state, &fixture.person, &entry.id, 2).await;
    take_back_approval(state, &fixture.person, &entry.id, 2).await
}

async fn edit_approved_entry(state: &LibraryState, person: &Caller, entry: &str, version: i64) {
    let changes = lorebay_core::KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        Some("Later summary".into()),
        None,
        None,
    )
    .unwrap();
    state
        .run_write(async |write| {
            lorebay_core::change_knowledge_entry(
                write,
                person,
                SPACE,
                lorebay_core::VersionedKnowledgeTarget::new(
                    lorebay_core::KnowledgeTarget::from_reference(entry.to_owned()).unwrap(),
                    version,
                )
                .unwrap(),
                changes,
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn agent_waiting_batch_hides_the_sponsors_not_me() {
    with_sqlite(async |fixture, _| assert_agent_cannot_take_back(fixture).await).await;
    with_postgres(assert_agent_cannot_take_back).await;
}

async fn assert_agent_cannot_take_back(fixture: &Fixture) {
    let (state, relayer) = setup(fixture).await;
    let (request, _) = approval_batch(fixture, &state).await;
    relay_approval(&state, &relayer, &request, 0).await;
    let waiting =
        list_agent_waiting_requests(&state, &relayer, page(), WaitingRequestFilters::default())
            .await
            .unwrap();
    let row = waiting
        .items
        .iter()
        .find(|item| item.request_id == request.details.id)
        .unwrap();
    let proposal = &row.request.as_ref().unwrap().proposals[0];
    let relay = proposal.relayed.as_ref().unwrap();
    assert!(relay.not_me.is_none());
    assert!(relay.not_me_command.is_none());
}

#[tokio::test]
async fn resolved_batch_summary_marks_the_taken_back_approval_for_its_agent() {
    with_sqlite(async |fixture, _| assert_batch_summary_take_back(fixture).await).await;
    with_postgres(assert_batch_summary_take_back).await;
}

async fn assert_batch_summary_take_back(fixture: &Fixture) {
    let (state, relayer) = setup(fixture).await;
    let (request, proposer) = approval_batch(fixture, &state).await;
    relay_approval(&state, &relayer, &request, 0).await;
    let entry = &request.details.proposals[0].target.id;
    edit_approved_entry(&state, &fixture.person, entry, 1).await;
    take_back_approval(&state, &fixture.person, entry, 1).await;
    assert_take_back_readback(fixture, entry, &request.details.id).await;

    assert_waiting_batch_take_back(&state, &relayer, &request, entry).await;

    let reviewer = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    relay_approval(&state, &reviewer, &request, 1).await;
    let proposer = Caller {
        channel: Some(ActorChannel::Mcp),
        ..proposer
    };
    let page = list_person_requests(
        &state,
        &proposer,
        SPACE,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        PersonRequestFilters::new(Some(PersonRequestStatus::Resolved), None).unwrap(),
    )
    .await
    .unwrap();
    let batch = page
        .items
        .iter()
        .find(|item| item.id == request.details.id)
        .unwrap();
    let relayed = batch
        .proposals
        .iter()
        .find(|item| &item.target.id == entry)
        .unwrap();
    assert_eq!(relayed.status, PersonRequestStatus::Approved);
    assert!(relayed.taken_back_by.is_some());
    let direct = batch
        .proposals
        .iter()
        .find(|item| item.id == request.details.proposals[1].id)
        .unwrap();
    assert!(direct.taken_back_by.is_none());
    assert_eq!(direct.channel_code.as_deref(), Some("web"));
    assert!(batch.resolution.as_ref().unwrap().relay.is_none());
}

async fn assert_waiting_batch_take_back(
    state: &LibraryState,
    agent: &Caller,
    request: &PersonRequest,
    entry: &str,
) {
    let waiting = list_agent_waiting_requests(
        state,
        agent,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        WaitingRequestFilters::default(),
    )
    .await
    .unwrap();
    let waiting_batch = waiting
        .items
        .iter()
        .find(|item| item.request_id == request.details.id)
        .unwrap()
        .request
        .as_ref()
        .unwrap();
    assert!(
        waiting_batch
            .proposals
            .iter()
            .find(|item| item.target.id == entry)
            .unwrap()
            .taken_back_by
            .is_some()
    );
}

#[tokio::test]
async fn not_me_knowledge_removes_relayed_restore_of_deleted_entry() {
    with_sqlite(async |fixture, _| take_back_restored_entry(fixture).await).await;
    with_postgres(take_back_restored_entry).await;
}

#[tokio::test]
async fn not_me_knowledge_offers_take_back_with_only_removal_predecessor() {
    with_sqlite(async |fixture, _| removal_predecessor_keeps_not_me(fixture).await).await;
    with_postgres(removal_predecessor_keeps_not_me).await;
}

async fn removal_predecessor_keeps_not_me(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let restored = relayed_restore(fixture, &state, &agent).await;
    let entry = &restored.details.proposals[0].target.id;
    let target = KnowledgeTarget::from_reference(entry.clone()).unwrap();
    state
        .run_write(async |write| {
            lorebay_core::erase_knowledge(
                write,
                &fixture.person,
                SPACE,
                lorebay_core::EraseKnowledgeInput {
                    target: Some(target.clone()),
                    proposal: None,
                    version: Some(1),
                    confirm: true,
                    name: Some("Restored guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let history =
        lorebay_core::list_knowledge_versions(&state, &fixture.person, SPACE, target, page())
            .await
            .unwrap();
    let restored_version = history.items.iter().find(|row| row.version == 3).unwrap();
    assert!(restored_version.not_me.is_some(), "{restored_version:?}");
    let taken_back = take_back_approval(&state, &fixture.person, entry, 3).await;
    assert_eq!(taken_back.entry.kind, Some(KnowledgeVersionKind::Deletion));
}

#[tokio::test]
async fn reopened_create_returns_proposal_conflict_instead_of_deleted_error() {
    with_sqlite(async |fixture, _| assert_reopened_create_conflict(fixture).await).await;
    with_postgres(assert_reopened_create_conflict).await;
}

async fn assert_reopened_create_conflict(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &fixture.person, "Reopened guide")
        .await
        .unwrap()
        .person_request;
    let approved = relay_approval(&state, &agent, &pending, 0).await;
    let entry_id = &approved.details.proposals[0].target.id;
    let taken_back = take_back_approval(&state, &fixture.person, entry_id, 1).await;
    assert_eq!(taken_back.entry.kind, Some(KnowledgeVersionKind::Deletion));
    let conflict = state
        .run_write(async |write| {
            lorebay_core::create_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                super::writes::new_entry("Reopened guide").unwrap(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(
        matches!(
            &conflict,
            lorebay_core::KnowledgeError::NameTakenByProposal { request_key, request_id }
                if Some(request_key.as_str()) == pending.details.key.as_deref()
                    && request_id == &pending.details.id
        ),
        "{conflict:?}"
    );
}

async fn relayed_restore(fixture: &Fixture, state: &LibraryState, agent: &Caller) -> PersonRequest {
    let pending = super::submit(state, &fixture.person, "Restored guide")
        .await
        .unwrap()
        .person_request;
    let pending = relay_approval(state, &fixture.person, &pending, 0).await;
    let entry = &pending.details.proposals[0].target.id;
    state
        .run_write(async |write| {
            delete_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::from_reference(entry.clone()).unwrap(),
                    1,
                )
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let pending = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.person,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::from_reference(entry.clone()).unwrap(),
                        2,
                    )
                    .unwrap(),
                    changes: KnowledgeChanges::new(
                        None,
                        lorebay_core::DisplayNameChange::Keep,
                        Some("Summary".into()),
                        Some("Proposed".into()),
                        None,
                    )
                    .unwrap(),
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    relay_approval(state, agent, &pending, 0).await
}

async fn take_back_restored_entry(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = relayed_restore(fixture, &state, &agent).await;
    let entry = &pending.details.proposals[0].target.id;
    let input = NotMeKnowledgeInput {
        version: Some(3),
        mark: None,
        confirm: false,
        quote: None,
        preview: None,
    };
    let preview = state
        .run_write(async |write| {
            not_me_knowledge(
                write,
                &fixture.person,
                SPACE,
                KnowledgeTarget::from_reference(entry.clone()).unwrap(),
                input,
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(
        matches!(&preview, PersonRequestError::ConfirmRequired { preview, .. }
        if preview == &["Removes Restored guide and reopens alice's change"]),
        "{preview:?}"
    );
    let taken_back = take_back_approval(&state, &fixture.person, entry, 3).await;
    let request = taken_back.request.as_ref().unwrap().expect_full();
    assert_eq!(taken_back.entry.version, Some(4));
    assert_eq!(taken_back.entry.kind, Some(KnowledgeVersionKind::Deletion));
    assert_eq!(request.details.status.as_str(), "pending");
    assert_eq!(
        request.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(request.details.proposals[0].status.as_str(), "pending");
    let current = lorebay_core::read_knowledge_entry(
        &state,
        &fixture.person,
        SPACE,
        KnowledgeTarget::from_reference(entry.clone()).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(current.kind, Some(KnowledgeVersionKind::Deletion));
    assert_eq!(current.version, Some(4));
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let reopened = relay_approval(&state, &web, request, 0).await;
    assert_eq!(reopened.details.status.as_str(), "resolved");
}

#[tokio::test]
async fn not_me_answer_reopens_failed_task_sponsor_question() {
    with_sqlite(async |fixture, _| failed_task_sponsor_answer(fixture).await).await;
    with_postgres(failed_task_sponsor_answer).await;
}

async fn failed_task_sponsor_answer(fixture: &Fixture) {
    fixture.space().await;
    let bob = writes::person(fixture, "bob").await.unwrap();
    writes::member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let task = fixture.task("Check release route").await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let (state, agent) = relay_state(
        fixture,
        Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        },
    );
    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(
            TaskFailureInput::builder()
                .reason(TaskReason::try_from("Route unavailable".to_owned()).unwrap())
                .build(),
        ))
        .build();
    state
        .run_write(async |w| finish_task(w, &fixture.agent, task_target(&task), finish).await)
        .await
        .unwrap();
    clock.advance(1);
    let question = ("Which route now?".into(), None);
    let asked = state
        .run_write(async |w| ask_task_sponsor(w, &bob, SPACE, &task.task_id, question).await)
        .await
        .unwrap();
    let id = &asked.request.details.id;
    let answer = RequestAnswer {
        text: Some("Use the reviewed route".into()),
        quote: Some("Use the reviewed route".into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |w| answer_request(w, &agent, SPACE, id, answer).await)
        .await
        .unwrap();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let decision = decision(fixture, id).await;
    let reopened = void(&state, &web, id, decision).await;
    assert_eq!(reopened.details.status, PersonRequestStatus::Pending);
    let read = read_person_request(&state, &bob, SPACE, id).await.unwrap();
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    assert_eq!(
        read.details.waits_on.unwrap().id,
        fixture.person.person_id()
    );
}

async fn assert_take_back_readback(fixture: &Fixture, entry: &str, request_id: &str) {
    let shared = shared_channel_state(fixture);
    for (state, concealed) in [(&shared, true), (&fixture.state, false)] {
        let read =
            lorebay_core::read_knowledge_taken_back(state, &fixture.agent, entry, request_id)
                .await
                .unwrap();
        assert_eq!(
            matches!(
                read.request,
                Some(lorebay_core::RequestRead::Waiting { .. })
            ),
            concealed
        );
    }
}

async fn answered_question_id(fixture: &Fixture, state: &LibraryState, agent: &Caller) -> String {
    let body = json!({"question":"Which way?"});
    let asked = questions::question(fixture, &fixture.agent, &fixture.person, body).await;
    let id = asked.unwrap().request.details.id;
    let answer = RequestAnswer {
        text: Some("East".into()),
        quote: Some("Go East.".into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |w| answer_request(w, agent, SPACE, &id, answer).await)
        .await
        .unwrap();
    id
}

#[tokio::test]
async fn taken_back_answer_stays_in_request_and_feed_after_new_answer() {
    with_sqlite(async |fixture, _| assert_taken_back_answer(fixture).await).await;
    with_postgres(assert_taken_back_answer).await;
}

async fn assert_taken_back_answer(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let bob = writes::person(fixture, "bob").await.unwrap();
    writes::member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let id = answered_question_id(fixture, &state, &agent).await;
    let first = decision(fixture, &id).await;
    void(&state, &fixture.person, &id, first).await;

    let open = read_person_request(&state, &bob, SPACE, &id).await.unwrap();
    assert_eq!(open.details.status, PersonRequestStatus::Pending);
    let mark = &open.details.taken_back_decisions[0];
    assert_eq!(mark.id, first);
    assert_eq!(mark.voided_by.id, fixture.person.person_id());
    let before = answer_feed_words(fixture, &state, &bob, &id, 1).await;
    assert_eq!(before.len(), 1, "{before:?}");
    assert!(before[0].contains("taken back by"), "{before:?}");
    let browser = super::super::helpers::browser(&fixture.person);
    let answer = RequestAnswer {
        text: Some("West".into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |write| answer_request(write, &browser, SPACE, &id, answer).await)
        .await
        .unwrap();
    let closed = read_person_request(&state, &bob, SPACE, &id).await.unwrap();
    assert_eq!(closed.details.taken_back_decisions[0].id, first);
    assert_eq!(closed.details.resolution.unwrap().outcome, "West");
    let after = answer_feed_words(fixture, &state, &bob, &id, 2).await;
    assert_eq!(after.len(), 2, "{after:?}");
    assert!(after[0].ends_with("West"), "{after:?}");
    assert_eq!(after[1], before[0]);
}

async fn answer_feed_words(
    fixture: &Fixture,
    state: &LibraryState,
    reader: &Caller,
    id: &str,
    answers: usize,
) -> Vec<String> {
    use lorebay_core::{FeedFilters, FeedPosition, list_feed};

    let request = id.parse::<Uuid>().unwrap();
    wait_for_events(&fixture.database, answers, |event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == request)
    })
    .await
    .unwrap();
    index_feed(fixture, 2, |record| record.id == request).await;
    let feed = list_feed(
        state,
        reader,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    feed.items
        .iter()
        .flat_map(|card| flat_lines(&card.lines))
        .filter(|line| line.kind == "answer")
        .map(|line| line.text.clone())
        .collect()
}

#[tokio::test]
async fn not_me_reaches_relayer_when_task_is_unheld() {
    with_sqlite(async |f, _| {
        let (state, juno) = setup(f).await;
        let task = f.task("Open task").await;
        let input = lorebay_core::AskQuestion::builder()
            .to(f.person.person_id.clone())
            .question("Which way?".to_owned())
            .task_id(Some(task.task_id.clone()))
            .build();
        let asked = state
            .run_write(async |w| lorebay_core::ask_question(w, &f.agent, SPACE, input).await)
            .await
            .unwrap();
        let id = asked.request.details.id;
        lorebay_core::list_arrivals(&state, &juno, None)
            .await
            .unwrap();
        let answer = RequestAnswer {
            text: Some("East".into()),
            quote: Some("Go East.".into()),
            ..RequestAnswer::default()
        };
        state
            .run_write(async |w| answer_request(w, &juno, SPACE, &id, answer).await)
            .await
            .unwrap();
        let decision = read_person_request(&state, &f.person, SPACE, &id)
            .await
            .unwrap()
            .details
            .resolution
            .and_then(|r| r.not_me)
            .and_then(|n| n.decision);
        let void = NotMeRequestInput {
            decision,
            ..NotMeRequestInput::default()
        };
        state
            .run_write(async |w| {
                not_me_request(w, &f.person, PersonRequestTarget::Id(&id), void).await
            })
            .await
            .unwrap();
        let items = lorebay_core::list_arrivals(&state, &juno, None)
            .await
            .unwrap()
            .items;
        assert!(items.iter().any(|item| item.kind == "not_me"), "{items:?}");
    })
    .await;
}

#[tokio::test]
async fn not_me_request_without_decision_refuses_another_person() {
    with_sqlite(async |f, _| other_person_refused_latest(f).await).await;
    with_postgres(other_person_refused_latest).await;
}

async fn other_person_refused_latest(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let other = writes::person(fixture, "other-decider").await.unwrap();
    add_space_member(&state, &fixture.person, SPACE, "other-decider", None)
        .await
        .unwrap();
    let id = answered_question_id(fixture, &state, &agent).await;
    let call_empty = async |caller: &Caller, req: &str| {
        let input = NotMeRequestInput::default();
        let target = PersonRequestTarget::Id(req);
        state
            .run_write(async |w| not_me_request(w, caller, target, input).await)
            .await
            .unwrap_err()
    };
    let err = call_empty(&other, &id).await;
    assert_eq!(err.code(), "validation.failed");
    let outsider = writes::person(fixture, "outsider").await.unwrap();
    let missing = call_empty(&outsider, &Uuid::now_v7().to_string()).await;
    let hidden = call_empty(&outsider, &id).await;
    assert_eq!(hidden.code(), missing.code());
    assert_eq!(hidden.message(), missing.message());
}

#[tokio::test]
async fn not_me_knowledge_skips_erased_previous_version() {
    with_sqlite(async |f, _| takes_back_around_erasure(f).await).await;
    with_postgres(takes_back_around_erasure).await;
}

async fn takes_back_around_erasure(f: &Fixture) {
    let (state, agent) = setup(f).await;
    let entry = relayed_versions(f, &state, &agent).await;
    state
        .run_write(async |w| {
            lorebay_core::erase_knowledge(
                w,
                &f.person,
                SPACE,
                lorebay_core::EraseKnowledgeInput {
                    target: Some(KnowledgeTarget::from_reference(entry.clone()).unwrap()),
                    proposal: None,
                    version: Some(2),
                    confirm: true,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let target = DecisionTarget::Knowledge {
        entry_id: Uuid::parse_str(&entry).unwrap(),
        version: 2,
    };
    let states = read_not_me_states(
        &f.database,
        Uuid::parse_str(&f.person.tenant_id).unwrap(),
        Uuid::parse_str(f.person.person_id()).unwrap(),
        &[target],
        state.settings(),
    )
    .await
    .unwrap();
    assert!(matches!(states[&target], NotMeRead::NotFound));
    let result = take_back_approval(&state, &f.person, &entry, 3).await;
    assert_eq!(result.entry.content.as_deref(), Some("Original"));
    let history = lorebay_core::list_knowledge_versions(
        &state,
        &f.person,
        SPACE,
        KnowledgeTarget::from_reference(entry).unwrap(),
        page(),
    )
    .await
    .unwrap();
    for provenance in [
        result.entry.provenance.as_ref().unwrap(),
        &history.items[0].provenance,
    ] {
        assert_eq!(
            provenance.written_by.as_ref().unwrap().person.id,
            f.person.person_id
        );
        assert!(provenance.approved_by.is_none());
        assert_eq!(provenance.put_back.as_ref().unwrap().version, 3);
        assert_eq!(provenance.put_back.as_ref().unwrap().from_version, 1);
    }
}

async fn relayed_versions(f: &Fixture, state: &LibraryState, agent: &Caller) -> String {
    let entry = create(state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    for number in 1..=2 {
        let changes = KnowledgeChanges::new(
            None,
            lorebay_core::DisplayNameChange::Keep,
            None,
            Some(format!("Revision {number}")),
            None,
        )
        .unwrap();
        let pending = state
            .run_write(async |w| {
                submit_person_request(
                    w,
                    &f.person,
                    PersonRequestSource::Space(SPACE),
                    PersonRequestContent::Change {
                        target: VersionedKnowledgeTarget::new(
                            KnowledgeTarget::from_reference(entry.id.clone()).unwrap(),
                            number,
                        )
                        .unwrap(),
                        changes,
                        rationale: None,
                    },
                )
                .await
            })
            .await
            .unwrap();
        relay_approval(state, agent, &pending.person_request, 0).await;
    }
    entry.id
}

#[tokio::test]
async fn not_me_knowledge_hides_approval_without_retained_previous_version() {
    with_sqlite(async |f, _| hides_unreversible_approval(f).await).await;
    with_postgres(hides_unreversible_approval).await;
}

async fn hides_unreversible_approval(f: &Fixture) {
    let (state, agent) = setup(f).await;
    let entry = relayed_versions(f, &state, &agent).await;
    let target = KnowledgeTarget::from_reference(entry.clone()).unwrap();
    for version in 1..=2 {
        state
            .run_write(async |w| {
                lorebay_core::erase_knowledge(
                    w,
                    &f.person,
                    SPACE,
                    lorebay_core::EraseKnowledgeInput {
                        target: Some(target.clone()),
                        proposal: None,
                        version: Some(version),
                        confirm: true,
                        name: Some("Guide".into()),
                    },
                )
                .await
            })
            .await
            .unwrap();
    }
    let history = lorebay_core::list_knowledge_versions(&state, &f.person, SPACE, target, page())
        .await
        .unwrap();
    let latest = &history.items[0];
    assert_eq!(latest.version, 3);
    assert!(latest.not_me.is_none(), "{latest:?}");
    let request = read_person_request(
        &state,
        &f.person,
        SPACE,
        latest.request_key.as_deref().unwrap(),
    )
    .await
    .unwrap();
    assert!(request.details.resolution.unwrap().not_me.is_none());
}

#[tokio::test]
async fn erased_approval_cannot_be_taken_back() {
    with_sqlite(async |f, _| refuses_erased_approval(f).await).await;
    with_postgres(refuses_erased_approval).await;
}

async fn refuses_erased_approval(f: &Fixture) {
    let (state, agent) = setup(f).await;
    let pending = super::submit(&state, &f.person, "Private guide")
        .await
        .unwrap()
        .person_request;
    let approved = relay_approval(&state, &agent, &pending, 0).await;
    let child = &approved.details.proposals[0];
    erase_text(&f.state, &f.person, (&child.id, &child.proposed_title))
        .await
        .unwrap();
    let before = read_person_request(&state, &f.person, SPACE, &pending.details.id)
        .await
        .unwrap();
    assert!(before.details.proposals[0].relayed.is_none());
    let resolution = before.details.resolution.as_ref().unwrap();
    assert!(resolution.relay.is_none());
    assert!(resolution.not_me.is_none());
    assert_eq!(
        resolution.channel_code,
        approved.details.resolution.as_ref().unwrap().channel_code
    );
    let error = state
        .run_write(async |write| {
            not_me_knowledge(
                write,
                &f.person,
                SPACE,
                KnowledgeTarget::from_reference(child.target.id.clone()).unwrap(),
                NotMeKnowledgeInput {
                    version: Some(1),
                    mark: None,
                    confirm: true,
                    quote: None,
                    preview: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(error.code(), "person_request.not_found");
    let after = read_person_request(&state, &f.person, SPACE, &pending.details.id)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(before).unwrap(),
        serde_json::to_value(after).unwrap()
    );
}

#[tokio::test]
async fn read_form_offer_opens_page_for_requests_a_form_never_takes() {
    with_sqlite(async |f, _| opens_page_by_setting(f).await).await;
    with_postgres(opens_page_by_setting).await;
}

async fn opens_page_by_setting(f: &Fixture) {
    let asked = ask_plain_approval(f).await;
    let plain = super::submit(&f.state, &f.person, "Team guide")
        .await
        .unwrap()
        .person_request;
    let rule = create(&f.state, &f.person, "RuleGuide", "Summary", "Original rule")
        .await
        .unwrap();
    let rule_req = submit_rule_change(&f.state, &f.agent, &rule.path)
        .await
        .person_request;
    let all_pages = DecisionPages {
        space: true,
        inbox: true,
        step_up: false,
    };
    let no_pages = DecisionPages {
        space: false,
        inbox: false,
        step_up: false,
    };
    let step_up_only = DecisionPages {
        space: false,
        inbox: false,
        step_up: true,
    };
    let approval_url = format!(
        "{}/team/{SPACE}/requests/{}",
        f.state.settings().web_base,
        asked.request.details.key.as_deref().unwrap()
    );
    assert_open_offer(
        offer_with_pages(f, all_pages, "ask_approval", &asked.request.details.id).await,
        Some(approval_url.as_str()),
        asked.request.details.key.as_deref(),
    );
    assert!(matches!(
        offer_with_pages(f, no_pages, "ask_approval", &asked.request.details.id).await,
        FormOffer::None
    ));
    assert_open_offer(
        offer_with_pages(f, all_pages, "propose_knowledge", &plain.details.id).await,
        plain.details.short_link.as_deref(),
        plain.details.key.as_deref(),
    );
    assert!(matches!(
        offer_with_pages(f, no_pages, "propose_knowledge", &plain.details.id).await,
        FormOffer::None
    ));
    assert!(matches!(
        offer_with_pages(f, step_up_only, "propose_knowledge", &plain.details.id).await,
        FormOffer::None
    ));
    assert_open_offer(
        offer_with_pages(f, step_up_only, "propose_knowledge", &rule_req.details.id).await,
        rule_req.details.short_link.as_deref(),
        rule_req.details.key.as_deref(),
    );
}

async fn ask_plain_approval(f: &Fixture) -> AskedRequest {
    let (default_state, default_agent) = setup(f).await;
    let input: lorebay_core::AskApproval =
        serde_json::from_value(json!({"to":f.person.person_id,"action":"Deploy"})).unwrap();
    default_state
        .run_write(async |w| lorebay_core::ask_approval(w, &default_agent, SPACE, input).await)
        .await
        .unwrap()
}

async fn offer_with_pages(
    f: &Fixture,
    decision_pages: DecisionPages,
    tool: &str,
    request_id: &str,
) -> FormOffer {
    let gates = Gates {
        decision_pages,
        ..Gates::default()
    };
    let (state, agent) = relay_state(f, gates);
    read_form_offer(&state, &agent, tool, request_id)
        .await
        .unwrap()
}

fn assert_open_offer(offer: FormOffer, expected_url: Option<&str>, expected_key: Option<&str>) {
    assert!(matches!(offer, FormOffer::Open { .. }), "{offer:?}");
    if let FormOffer::Open { url, key } = offer {
        assert_eq!(Some(url.as_str()), expected_url);
        assert_eq!(key.as_deref(), expected_key);
    }
}

async fn submit_rule_change(
    state: &LibraryState,
    caller: &Caller,
    path: &str,
) -> SubmittedPersonRequest {
    state
        .run_write(async |w| {
            submit_person_request(
                w,
                caller,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::new(Some(path.to_owned()), None).unwrap(),
                        1,
                    )
                    .unwrap(),
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        None,
                        Some("Proposed rule".into()),
                        Some(true),
                    )
                    .unwrap(),
                    rationale: Some("Promote to rule".into()),
                },
            )
            .await
        })
        .await
        .unwrap()
}
