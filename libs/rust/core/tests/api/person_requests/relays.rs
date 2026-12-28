use std::collections::HashMap;
use std::sync::Arc;

use lorebay_core::{
    ActorChannel, Caller, DecisionTarget, DisplayNameChange, Event, KnowledgeChanges,
    KnowledgeEntry, KnowledgeProposalFilters, KnowledgePutBackChange, KnowledgeTarget,
    KnowledgeVersionKind, KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry,
    NotMeKnowledgeInput, NotMeRead, NotMeRequestInput, PageOptions, PersonRequest,
    PersonRequestContent, PersonRequestError, PersonRequestRejection, PersonRequestSource,
    PersonRequestStatus, PersonRequestTarget, Position, RelaySignIn, RelayVendor, RequestAnswer,
    SpaceRole, VersionedKnowledgeTarget, add_pin, add_space_member, answer_request,
    answer_request_in_namespace, approve_person_request, create_knowledge_entry,
    delete_knowledge_entry, list_knowledge_proposals, list_knowledge_versions, not_me_knowledge,
    not_me_request, read_events, read_knowledge_entry, read_not_me_states, read_person_request,
    reject_person_request, roll_back_knowledge_entry, submit_person_request,
    submit_person_requests, withdraw_person_request,
};
use lorebay_http::PageSizes;
use serde_json::json;
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, Pause, SPACE, TestCallerResolver, change_space_member_role, new_task, page,
    target as task_target, wait_for_database_lock_waiters, wait_for_events, with_postgres,
    with_sqlite,
};
use super::{questions, writes};

const WORDS: &str = "Please decline this change.";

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
    resolver.set_relay_sign_in(
        &id,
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
        },
    );
    gates.caller = Some(resolver);
    let state = fixture.state_with(gates);
    let agent = Caller {
        agent_sign_in_id: Some(id),
        channel: Some(ActorChannel::Mcp),
        ..fixture.agent.clone()
    };
    (state, agent)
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

pub(super) async fn decision(fixture: &Fixture, request: &str) -> Uuid {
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

pub(super) async fn void(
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
async fn relayed_decline_records_moment_for_sam_and_voiding_records_decision_voided() {
    with_sqlite(async |fixture, _| relay_events(fixture).await).await;
    with_postgres(relay_events).await;
}

async fn relay_events(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = super::submit(&state, &agent, "Relayed")
        .await
        .unwrap()
        .person_request;
    decline(&state, &agent, SPACE, &pending.details.id).await;
    let decision = decision(fixture, &pending.details.id).await;
    void(&state, &fixture.person, &pending.details.id, decision).await;
    let own = super::submit(&state, &agent, "Direct")
        .await
        .unwrap()
        .person_request;
    decline(&state, &fixture.person, SPACE, &own.details.id).await;
    self::decision(fixture, &own.details.id).await;
    let events = read_events(&fixture.database, Position::START, 1_000)
        .await
        .unwrap();
    let relayed = events
        .iter()
        .find(|event| {
            event.kind == "request.resolved" && event.metadata["decision"] == json!(decision)
        })
        .unwrap();
    assert_eq!(
        relayed.recipients,
        vec![Uuid::parse_str(fixture.person.person_id()).unwrap()]
    );
    let voided = events
        .iter()
        .find(|event| event.kind == "request.decision_voided")
        .unwrap();
    assert_eq!(voided.metadata["decision"], json!(decision));
    let states = voided.states.as_ref().unwrap();
    assert_eq!(states.before.as_deref(), Some("resolved"));
    assert_eq!(states.after.as_deref(), Some("pending"));
    assert_eq!(
        voided.metadata["waits_on_after"],
        fixture.person.person_id()
    );
    assert!(voided.recipients.is_empty());
    let direct = events
        .iter()
        .rev()
        .find(|event| event.kind == "request.resolved")
        .unwrap();
    assert!(direct.recipients.is_empty());
    for event in [relayed, voided] {
        assert!(!serde_json::to_string(event).unwrap().contains(WORDS));
    }
}

#[tokio::test]
async fn read_not_me_states_answers_knowledge_targets() {
    with_sqlite(async |fixture, _| knowledge_states(fixture).await).await;
    with_postgres(knowledge_states).await;
}

async fn approval_batch(fixture: &Fixture, state: &LibraryState) -> PersonRequest {
    let harbor = fixture.agent_named(&fixture.person, "Harbor").await;
    state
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
        .person_request
}

async fn relay_approval(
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

async fn take_back_approval(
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
                    version,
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
    let pending = approval_batch(fixture, &state).await;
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
    crate::catch_up::index_feed(fixture, 1, |record| record.id == entry).await;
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
    let proposal = &taken_back.request.details.proposals[0];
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
async fn relayed_approval_records_moment_and_not_me_records_taken_back() {
    with_sqlite(async |fixture, _| approval_events(fixture).await).await;
    with_postgres(approval_events).await;
}

#[tokio::test]
async fn approve_person_request_tells_nobody_of_a_not_me_reversal() {
    with_sqlite(async |fixture, _| approve_reversal(fixture).await).await;
    with_postgres(approve_reversal).await;
}

async fn approve_reversal(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let bob = writes::person(fixture, "bob").await.unwrap();
    writes::member(fixture, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    writes::person(fixture, "carol").await.unwrap();
    writes::member(fixture, "carol", SpaceRole::Owner)
        .await
        .unwrap();
    let new = writes::new_entry("Guide").unwrap();
    let created = state
        .run_write(async |write| {
            lorebay_core::create_knowledge_entry(write, &fixture.person, SPACE, new).await
        })
        .await
        .unwrap();
    let entry = writes::direct_entry(created).unwrap().entry.id;
    let summary = (1, Some("Bob's summary"), None);
    let outcome = change_entry(&state, &bob, &entry, summary).await;
    let proposed = match outcome {
        lorebay_core::KnowledgeWriteOutcome::Proposed(proposed) => Some(proposed),
        _ => None,
    };
    relay_approval(&state, &agent, &proposed.unwrap().person_request, 0).await;
    let later = (2, None, Some("Later body"));
    change_entry(&state, &fixture.person, &entry, later).await;
    let reversal = take_back_approval(&state, &fixture.person, &entry, 2).await;
    let request = &reversal.request.details;
    let proposal = &request.proposals[0];

    change_space_member_role(
        &state,
        &fixture.person,
        SPACE,
        "alice",
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let accepted = super::approve(&state, &fixture.person, &proposal.id, proposal.hash.clone())
        .await
        .unwrap();
    assert!(accepted.details.proposals[0].approval_mark.is_none());
    assert_reversal_provenance(&state, &fixture.person, &entry).await;

    let approved = |event: &Event| {
        event.kind == "knowledge.approved" && event.metadata["request"] == request.id
    };
    let events = wait_for_events(&fixture.database, 1, approved)
        .await
        .unwrap();
    let event = events.iter().find(|event| approved(event)).unwrap();
    assert_eq!(event.recipients, Vec::<Uuid>::new());
}

async fn assert_reversal_provenance(state: &LibraryState, caller: &Caller, entry: &str) {
    let target = KnowledgeTarget::from_reference(entry.to_owned()).unwrap();
    let versions = list_knowledge_versions(state, caller, SPACE, target, page())
        .await
        .unwrap();
    assert_eq!(versions.items[0].version, 4);
    let provenance = &versions.items[0].provenance;
    assert!(provenance.written_by.is_none() && provenance.mark.is_none());
}

async fn change_entry(
    state: &LibraryState,
    caller: &Caller,
    entry: &str,
    (version, summary, content): (i64, Option<&str>, Option<&str>),
) -> lorebay_core::KnowledgeWriteOutcome<lorebay_core::KnowledgeEntryWrite> {
    let target = KnowledgeTarget::from_reference(entry.to_owned()).unwrap();
    let target = VersionedKnowledgeTarget::new(target, version).unwrap();
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        summary.map(str::to_owned),
        content.map(str::to_owned),
        None,
    )
    .unwrap();
    state
        .run_write(async |write| {
            lorebay_core::change_knowledge_entry(write, caller, SPACE, target, changes).await
        })
        .await
        .unwrap()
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
    let request_id = &reversal.request.details.id;
    state
        .run_write(async |write| {
            lorebay_core::dismiss_person_request(
                write,
                &fixture.person,
                SPACE,
                &reversal.request.details.proposals[0].id,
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
        DecisionTarget::Request { .. } => None,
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
    let pending = super::submit(state, &fixture.person, "Reversing create")
        .await
        .unwrap()
        .person_request;
    relay_approval(state, agent, &pending, 0).await;
    let entry = &pending.details.proposals[0].target.id;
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
                &fixture.person,
                SPACE,
                lorebay_core::VersionedKnowledgeTarget::new(
                    lorebay_core::KnowledgeTarget::from_reference(entry.clone()).unwrap(),
                    1,
                )
                .unwrap(),
                changes,
            )
            .await
        })
        .await
        .unwrap();
    take_back_approval(state, &fixture.person, entry, 1).await
}

#[tokio::test]
async fn not_me_knowledge_removes_relayed_restore_of_deleted_entry() {
    with_sqlite(async |fixture, _| take_back_restored_entry(fixture).await).await;
    with_postgres(take_back_restored_entry).await;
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
        version: 3,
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
    assert_eq!(taken_back.entry.version, Some(4));
    assert_eq!(taken_back.entry.kind, Some(KnowledgeVersionKind::Deletion));
    assert_eq!(taken_back.request.details.status.as_str(), "pending");
    assert_eq!(
        taken_back.request.details.waits_on.as_ref().unwrap().id,
        fixture.person.person_id
    );
    assert_eq!(
        taken_back.request.details.proposals[0].status.as_str(),
        "pending"
    );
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
    let reopened = relay_approval(&state, &web, &taken_back.request, 0).await;
    assert_eq!(reopened.details.status.as_str(), "resolved");
}

#[tokio::test]
async fn not_me_knowledge_restored_entry_serializes_pin_add() {
    with_postgres(async |fixture| {
        let (state, agent) = setup(fixture).await;
        let pending = relayed_restore(fixture, &state, &agent).await;
        let entry = pending.details.proposals[0].target.id.clone();
        let held = Pause::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let target = entry.clone();
        let removing =
            tokio::spawn(async move { take_back_approval(&first, &person, &target, 3).await });
        held.reached().await;
        let second = fixture.state.clone();
        let person = fixture.person.clone();
        let pinning = tokio::spawn(async move {
            second
                .run_write(async |write| add_pin(write, &person, SPACE, (&entry, None), None).await)
                .await
        });
        let waiting = wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
            queries[0].contains("space_pin_lock")
        })
        .await;
        held.release();
        let taken_back = removing.await.unwrap();
        assert_eq!(taken_back.entry.kind, Some(KnowledgeVersionKind::Deletion));
        let result = pinning.await.unwrap();
        assert!(result.is_err(), "Pin added after entry removal: {result:?}");
        assert_eq!(
            result.unwrap_err().problem().unwrap().code.code,
            "not_found.generic"
        );
        waiting.unwrap();
    })
    .await;
}

#[tokio::test]
async fn not_me_knowledge_opens_removal_reversal_after_relayed_restore() {
    with_sqlite(async |fixture, _| take_back_restored_entry_after_later_edit(fixture).await).await;
    with_postgres(take_back_restored_entry_after_later_edit).await;
}

async fn take_back_restored_entry_after_later_edit(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let pending = relayed_restore(fixture, &state, &agent).await;
    let entry = &pending.details.proposals[0].target.id;
    let target = KnowledgeTarget::from_reference(entry.clone()).unwrap();
    let changes = KnowledgeChanges::new(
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
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(target.clone(), 3).unwrap(),
                changes,
            )
            .await
        })
        .await
        .unwrap();
    let preview = state
        .run_write(async |write| {
            not_me_knowledge(
                write,
                &fixture.person,
                SPACE,
                target,
                NotMeKnowledgeInput::builder().version(3).build(),
            )
            .await
        })
        .await
        .unwrap_err();
    let taken_back = take_back_approval(&state, &fixture.person, entry, 3).await;
    assert!(
        matches!(&preview, PersonRequestError::ConfirmRequired { preview, .. }
        if preview == &["Keeps v4 of Restored guide and opens a Proposal reversing v3's change; the Proposal removes the entry"]),
        "{preview:?}"
    );
    assert_eq!(taken_back.entry.version, Some(4));
    assert_eq!(taken_back.entry.kind, Some(KnowledgeVersionKind::Content));
    assert_eq!(taken_back.entry.summary.as_deref(), Some("Later summary"));
    let proposal = &taken_back.request.details.proposals[0];
    assert_eq!(taken_back.request.details.status.as_str(), "pending");
    assert_eq!(proposal.action, lorebay_core::PersonRequestAction::Delete);
    assert_eq!(proposal.base_version, Some(3));
    assert_eq!(proposal.outdated, Some(false));
    let offered = proposal.decisions.iter().map(|d| d.operation.as_str());
    assert_eq!(offered.collect::<Vec<_>>(), ["dismiss_knowledge"]);
    assert!(!listed_as_viewed(&state, &fixture.person).await);
}

/// Whether the space's one open review counts as viewed.
async fn listed_as_viewed(state: &LibraryState, caller: &Caller) -> bool {
    let page = PageOptions::new(None, None, PageSizes::default()).unwrap();
    let filters = KnowledgeProposalFilters::default();
    let listed = list_knowledge_proposals(state, caller, SPACE, page, filters)
        .await
        .unwrap();
    listed.page.items[0].proposals[0].viewed
}

#[tokio::test]
async fn relayed_answer_beats_sams_held_pick() {
    with_sqlite(async |fixture, _| beats_pick(fixture).await).await;
    with_postgres(beats_pick).await;
}

async fn beats_pick(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let asked = questions::hold_question(fixture, &web).await.unwrap();
    let id = asked.request.details.id.clone();
    let words = serde_json::to_value(&asked.request).unwrap();
    let pick = json!({"option":words["words"]["options"][1]["id"],"hold":true});
    questions::answer(fixture, &web, &id, pick).await.unwrap();
    let input = RequestAnswer {
        text: Some("East".into()),
        quote: Some("Go East.".into()),
        ..RequestAnswer::default()
    };
    state
        .run_write(async |write| answer_request(write, &agent, SPACE, &id, input).await)
        .await
        .unwrap();
    assert_pick_beaten(&state, &web, &id).await;
    let is_resolved = |event: &Event| event.kind == "request.resolved";
    let events = wait_for_events(&fixture.database, 1, is_resolved)
        .await
        .unwrap();
    let resolved = events.iter().find(|event| is_resolved(event));
    let person = Uuid::parse_str(web.person_id()).unwrap();
    assert!(resolved.unwrap().recipients.contains(&person));
    let input = json!({"decision":decision(fixture, &id).await});
    let input = serde_json::from_value(input).unwrap();
    state
        .run_write(async |write| {
            not_me_request(write, &web, PersonRequestTarget::Id(&id), input).await
        })
        .await
        .unwrap();
    assert_pick_beaten(&state, &web, &id).await;
}

async fn assert_pick_beaten(state: &LibraryState, person: &Caller, id: &str) {
    let request = read_person_request(state, person, SPACE, id).await.unwrap();
    let hold = request.details.hold.unwrap();
    assert_eq!(
        (hold.kind.as_str(), hold.state.as_str()),
        ("pick", "beaten")
    );
    let beaten = hold.beaten_by.unwrap();
    assert_eq!(beaten.by.id, person.person_id());
    assert_eq!(beaten.channel, "in chat, relayed by research (Juno)");
    assert_eq!(beaten.channel_code.as_deref(), Some("chat_relay"));
    let values = json!({"agent":"research","vendor":"Juno"});
    assert_eq!(serde_json::to_value(beaten.channel_values).unwrap(), values);
}

async fn not_me_latest(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
) -> Result<PersonRequest, PersonRequestError> {
    let input = serde_json::from_value(json!({})).unwrap();
    let target = PersonRequestTarget::Id(id);
    state
        .run_write(async |w| not_me_request(w, caller, target, input).await)
        .await
        .map(|d| d.request)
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
    assert_taken_back_answer_feed(fixture, &state, &bob, &id).await;
}

async fn assert_taken_back_answer_feed(
    fixture: &Fixture,
    state: &LibraryState,
    reader: &Caller,
    id: &str,
) {
    use lorebay_core::{FeedFilters, FeedPosition, list_feed};

    let request = id.parse::<Uuid>().unwrap();
    wait_for_events(&fixture.database, 2, |event| {
        event.kind == "request.resolved"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == request)
    })
    .await
    .unwrap();
    crate::catch_up::index_feed(fixture, 2, |record| record.id == request).await;
    let feed = list_feed(
        state,
        reader,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let lines: Vec<_> = feed
        .items
        .iter()
        .flat_map(|card| crate::catch_up::flat_lines(&card.lines))
        .filter(|line| line.kind == "answer")
        .collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines.iter().any(|line| line.text.contains("taken back by")));
    assert!(lines.iter().any(|line| line.text.ends_with("West")));
}

#[tokio::test]
async fn not_me_request_without_decision_takes_back_latest_relay() {
    with_sqlite(async |f, _| latest_relay_taken_back(f).await).await;
    with_postgres(latest_relay_taken_back).await;
}

async fn latest_relay_taken_back(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let relayer = Caller {
        agent_sign_in_id: agent.agent_sign_in_id.clone(),
        channel: Some(ActorChannel::Mcp),
        ..fixture.agent_named(&fixture.person, "relayer").await
    };
    let task = fixture.task("Batch task").await;
    let contents = ["First", "Second"]
        .map(|n| writes::create(n).unwrap())
        .into();
    let req = state
        .run_write(async |w| {
            let src = PersonRequestSource::Task(task_target(&task));
            submit_person_requests(w, &agent, src, contents).await
        })
        .await
        .unwrap()
        .swap_remove(0)
        .person_request;
    let (id, p0, p1) = (
        &req.details.id,
        &req.details.proposals[0],
        &req.details.proposals[1],
    );
    let mut rej = PersonRequestRejection::new(p0.hash.clone(), None, None, None).unwrap();
    rej.quote = Some(WORDS.into());
    state
        .run_write(async |w| reject_person_request(w, &relayer, SPACE, &p0.id, rej).await)
        .await
        .unwrap();
    let words = (p1.hash.clone(), Some("Looks good.".into()));
    state
        .run_write(async |w| approve_person_request(w, &relayer, SPACE, &p1.id, words).await)
        .await
        .unwrap();
    let reopened = not_me_latest(&state, &fixture.person, id).await.unwrap();
    assert_eq!(
        reopened.details.proposals[0].status,
        PersonRequestStatus::Pending
    );
    assert_eq!(
        reopened.details.proposals[1].status,
        PersonRequestStatus::Approved
    );
    let err = not_me_latest(&state, &fixture.person, id)
        .await
        .unwrap_err();
    assert_eq!(err.code(), "validation.failed");
    assert!(err.to_string().contains("not_me_knowledge"), "{err}");
    let (bot_state, bot) = relay_state_with(fixture, Gates::default(), true);
    let err = not_me_latest(&bot_state, &bot, id).await.unwrap_err();
    assert_eq!(err.code(), "request.relay_not_allowed");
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
    let err = not_me_latest(&state, &other, &id).await.unwrap_err();
    assert_eq!(err.code(), "person_request.not_found");
    let outsider = writes::person(fixture, "outsider").await.unwrap();
    let missing = not_me_latest(&state, &outsider, &Uuid::now_v7().to_string())
        .await
        .unwrap_err();
    let hidden = not_me_latest(&state, &outsider, &id).await.unwrap_err();
    assert_eq!(hidden.code(), missing.code());
    assert_eq!(hidden.message(), missing.message());
}

#[tokio::test]
async fn history_and_entry_keep_text_origin_across_take_back_and_restore() {
    with_sqlite(async |fixture, _| provenance_across_take_back_and_restore(fixture).await).await;
    with_postgres(provenance_across_take_back_and_restore).await;
}

async fn seed_guide_and_relay_v2(
    fixture: &Fixture,
    state: &LibraryState,
    agent: &Caller,
    contributor: &Caller,
) -> (KnowledgeEntry, KnowledgeEntry) {
    let created = state
        .run_write(async |write| {
            let entry = NewKnowledgeEntry::new(
                "Guide".to_owned(),
                None,
                "First summary".to_owned(),
                "First body".to_owned(),
            )
            .unwrap();
            create_knowledge_entry(write, &fixture.person, SPACE, entry).await
        })
        .await
        .unwrap();
    let v1 = Some(created)
        .and_then(|outcome| match outcome {
            KnowledgeWriteOutcome::Direct(write) => Some(write.entry),
            KnowledgeWriteOutcome::Proposed(_) => None,
        })
        .unwrap();
    let writer_agent = fixture.agent_named(contributor, "writer-agent").await;
    fixture.join_agent(&writer_agent, SPACE).await;
    let task = new_task(state, &writer_agent, "Update guide").await;
    let proposal_req = state
        .run_write(async |write| {
            let target = KnowledgeTarget::from_reference(v1.id.clone()).unwrap();
            let changes = KnowledgeChanges::new(
                None,
                DisplayNameChange::Keep,
                Some("Second summary".to_owned()),
                Some("Second body".to_owned()),
                None,
            )
            .unwrap();
            submit_person_request(
                write,
                &writer_agent,
                PersonRequestSource::Task(task_target(&task)),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(target, 1).unwrap(),
                    changes,
                    rationale: Some("Update guide".to_owned()),
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    relay_approval(state, agent, &proposal_req, 0).await;
    let target = KnowledgeTarget::from_reference(v1.id.clone()).unwrap();
    let v2 = read_knowledge_entry(state, &fixture.person, SPACE, target)
        .await
        .unwrap();
    (v1, v2)
}

async fn restore_guide(
    state: &LibraryState,
    actor: &Caller,
    entry_id: &str,
    from: i64,
    current: i64,
) {
    state
        .run_write(async |write| {
            let target = KnowledgeTarget::from_reference(entry_id.to_owned()).unwrap();
            let versioned = VersionedKnowledgeTarget::new(target, current).unwrap();
            roll_back_knowledge_entry(write, actor, SPACE, versioned, from).await
        })
        .await
        .unwrap();
}

async fn provenance_across_take_back_and_restore(fixture: &Fixture) {
    let (state, agent) = setup(fixture).await;
    let contributor = writes::person(fixture, "writer").await.unwrap();
    let restorer = writes::person(fixture, "restorer").await.unwrap();
    add_space_member(&state, &fixture.person, SPACE, "writer", None)
        .await
        .unwrap();
    add_space_member(
        &state,
        &fixture.person,
        SPACE,
        "restorer",
        Some(SpaceRole::Admin),
    )
    .await
    .unwrap();
    let (v1, v2) = seed_guide_and_relay_v2(fixture, &state, &agent, &contributor).await;
    let v1_p = v1.provenance.as_ref().unwrap();
    let v2_p = v2.provenance.as_ref().unwrap();
    assert_eq!(
        v2_p.approved_by.as_ref().unwrap().id,
        fixture.person.person_id
    );
    take_back_approval(&state, &fixture.person, &v1.id, 2).await;
    restore_guide(&state, &restorer, &v1.id, 3, 3).await;
    restore_guide(&state, &restorer, &v1.id, 2, 4).await;
    assert_provenance_history(
        &state,
        &fixture.person,
        (&contributor, &restorer),
        (&v1.id, v1_p.at, v2_p.at),
    )
    .await;
}

async fn assert_provenance_history(
    state: &LibraryState,
    owner: &Caller,
    (contributor, restorer): (&Caller, &Caller),
    (entry_id, v1_at, v2_at): (&str, i64, i64),
) {
    let target = KnowledgeTarget::from_reference(entry_id.to_owned()).unwrap();
    let history = list_knowledge_versions(state, owner, SPACE, target, page())
        .await
        .unwrap();
    let by_ver = |n: i64| history.items.iter().find(|row| row.version == n).unwrap();
    let (v2, v3, v4, v5) = (by_ver(2), by_ver(3), by_ver(4), by_ver(5));
    let v2_tb = v2.taken_back.as_ref().unwrap();
    assert_eq!(v2_tb.version, 2);
    assert_eq!(v2_tb.by.id, owner.person_id);
    assert_eq!(
        v2_tb.line,
        format!("v2 taken back by {} (Not me)", v2_tb.by.name)
    );
    assert!(v2.provenance.approved_by.is_none() && v2.provenance.channel.is_none());
    let v3_tb = v3.taken_back.as_ref().unwrap();
    assert_eq!(v3_tb.version, 2);
    assert_eq!(v3_tb.line, v2_tb.line);
    for row in [v3, v4] {
        assert_eq!(
            row.provenance.written_by.as_ref().unwrap().person.id,
            owner.person_id
        );
        assert_eq!(row.provenance.at, v1_at);
    }
    let v4_pb = v4.provenance.put_back.as_ref().unwrap();
    assert_eq!(v4_pb.change, KnowledgePutBackChange::Restored);
    assert_eq!(v4_pb.version, 3);
    assert_eq!(v4_pb.by.id, restorer.person_id);
    assert_eq!(v4_pb.line, format!("restored by {} from v3", v4_pb.by.name));
    assert_eq!(
        v5.provenance.written_by.as_ref().unwrap().person.id,
        contributor.person_id
    );
    assert_eq!(v5.provenance.at, v2_at);
    assert!(v5.provenance.approved_by.is_none());
    let v5_pb = v5.provenance.put_back.as_ref().unwrap();
    assert_eq!(v5_pb.change, KnowledgePutBackChange::Restored);
    assert_eq!(v5_pb.version, 2);
    let target = KnowledgeTarget::from_reference(entry_id.to_owned()).unwrap();
    let current = read_knowledge_entry(state, owner, SPACE, target)
        .await
        .unwrap();
    let cp = current.provenance.as_ref().unwrap();
    assert_eq!(
        cp.written_by.as_ref().unwrap().person.id,
        contributor.person_id
    );
    assert!(cp.approved_by.is_none());
    assert_eq!(cp.at, v2_at);
    assert_eq!(cp.put_back.as_ref().unwrap().version, 2);
}
