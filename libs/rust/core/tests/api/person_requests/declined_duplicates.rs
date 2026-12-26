use std::sync::Arc;

use chrono::{DateTime, Utc};
use lorebay_core::{
    ActorChannel, Caller, CreatedTask, DeclineReason, FeedFilters, FeedPosition, InboxPlace,
    InboxRequestFilters, KnowledgeEntry, KnowledgeTarget, LibraryState, PersonRequestError,
    PersonRequestFilters, PersonRequestListItem, PersonRequestRejection, PersonRequestSource,
    PersonRequestWrite, SubmittedPersonRequest, TaskOutlineContent, TaskOutlineInput,
    VersionedKnowledgeTarget, WaitingRequestFilters, approve_person_request,
    create_knowledge_entry, delete_knowledge_entry, list_agent_waiting_requests, list_arrivals,
    list_feed, list_inbox_requests, list_person_requests, list_waiting_requests,
    read_person_request, read_task_outline, reject_person_request, submit_person_requests,
};
use lorebay_storage::{Scope, ScopeKind};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};

use super::super::catch_up::{index_change_at, request_event};

use super::super::declined_duplicates::RefuseReadTarget;
use super::super::helpers::{Fixture, Gates, SPACE, page, target, uid, with_postgres, with_sqlite};
use super::super::pins::{space_id, tombstone};
use super::super::task_outline::checkpoint;
use super::writes::{create, direct_entry, new_entry, proposal, submitted_hash};

const NOTE: &str = "Merged";

struct Declined {
    owner: Caller,
    task: CreatedTask,
    entry: KnowledgeEntry,
    batch: SubmittedPersonRequest,
}

#[tokio::test]
async fn decline_knowledge_hides_duplicate_from_refused_reader() {
    with_postgres(assert_refused_reader).await;
    with_sqlite(async |fixture, _| assert_refused_reader(fixture).await).await;
}

#[tokio::test]
async fn decline_knowledge_drops_duplicate_when_erased() {
    with_postgres(assert_erased).await;
    with_sqlite(async |fixture, _| assert_erased(fixture).await).await;
}

#[tokio::test]
async fn decline_knowledge_names_duplicate_only_to_its_readers() {
    with_postgres(assert_each_reader).await;
    with_sqlite(async |fixture, _| assert_each_reader(fixture).await).await;
}

#[tokio::test]
async fn decline_knowledge_refuses_unreadable_duplicate() {
    with_postgres(assert_refused_names).await;
    with_sqlite(async |fixture, _| assert_refused_names(fixture).await).await;
}

async fn assert_refused_reader(fixture: &Fixture) {
    let declined = setup(fixture).await;
    let refused = refused_state(fixture, declined.entry.id.clone(), false);
    assert_reads(&refused, &declined.owner, &declined, (None, 2)).await;
    let space = space_id(fixture).await.to_string();
    let refused_space = refused_state(fixture, space, false);
    assert_reads(&refused_space, &declined.owner, &declined, (None, 0)).await;

    let reason = (DeclineReason::NotNeeded, None, None);
    let written = decline(&refused, &declined.owner, (&declined.batch, 1), reason)
        .await
        .unwrap();
    assert_declined(&written.request.details, None);
}

async fn assert_erased(fixture: &Fixture) {
    let declined = setup(fixture).await;
    erase_entry(fixture, &declined.entry).await;
    assert_reads(&fixture.state, &declined.owner, &declined, (None, 2)).await;
}

async fn assert_each_reader(fixture: &Fixture) {
    let declined = setup(fixture).await;
    let (owner, entry) = (&declined.owner, &declined.entry);
    assert_reads(&fixture.state, &fixture.agent, &declined, (Some(entry), 2)).await;
    assert_decline_arrivals(&fixture.state, &fixture.agent, &declined, Some("Guide")).await;

    let narrowed = refused_state(fixture, entry.id.clone(), true);
    assert_reads(&narrowed, &fixture.agent, &declined, (None, 2)).await;
    assert_decline_arrivals(&narrowed, &fixture.agent, &declined, None).await;
    assert_reads(&narrowed, owner, &declined, (Some(entry), 2)).await;

    let target = KnowledgeTarget::from_reference(entry.id.clone()).unwrap();
    let target = VersionedKnowledgeTarget::new(target, 1).unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, target).await
        })
        .await
        .unwrap();
    assert_reads(&fixture.state, &fixture.agent, &declined, (None, 2)).await;
    assert_decline_arrivals(&fixture.state, &fixture.agent, &declined, None).await;
    assert_reads(&fixture.state, owner, &declined, (Some(entry), 2)).await;
}

async fn assert_decline_arrivals(
    state: &LibraryState,
    agent: &Caller,
    declined: &Declined,
    duplicate_path: Option<&str>,
) {
    let label = duplicate_path.map_or_else(
        || "Duplicate".to_owned(),
        |path| format!("Duplicate of {path}"),
    );
    let r2_id = &declined.batch.person_request.details.id;
    let items = list_arrivals(state, agent, None).await.unwrap().items;
    let single = items
        .iter()
        .find(|item| item.kind == "answer" && item.request_id.as_deref() != Some(r2_id.as_str()))
        .unwrap();
    let batch = items
        .iter()
        .find(|item| item.kind == "answer" && item.request_id.as_deref() == Some(r2_id.as_str()))
        .unwrap();
    assert!(
        single
            .words
            .as_deref()
            .unwrap()
            .contains(&format!("'{label}'")),
        "{:?}",
        single.words
    );
    assert!(
        batch
            .words
            .as_deref()
            .unwrap()
            .contains(&format!("'{label}: {NOTE}'")),
        "{:?}",
        batch.words
    );
}

async fn assert_refused_names(fixture: &Fixture) {
    fixture.space().await;
    let entry = publish(fixture).await;
    let open = proposal(fixture, &fixture.agent, "Second").await.unwrap();
    let space = space_id(fixture).await.to_string();
    let name = async |state: &LibraryState, of: &str| {
        let reason = (DeclineReason::Duplicate, Some(of), None);
        let refused = decline(state, &fixture.person, (&open, 0), reason).await;
        assert!(matches!(
            refused,
            Err(PersonRequestError::InvalidDuplicateOf)
        ));
    };
    name(&fixture.state, "K-999").await;
    for target in [Some(entry.id.clone()), Some(space), None] {
        let state = match target {
            Some(target) => refused_state(fixture, target, false),
            None => {
                erase_entry(fixture, &entry).await;
                fixture.state.clone()
            }
        };
        name(&state, &entry.key).await;
    }
    let key = open.person_request.details.key.as_deref().unwrap();
    let pending = read_person_request(&fixture.state, &fixture.person, SPACE, key)
        .await
        .unwrap();
    assert_eq!(pending.details.status.as_str(), "pending");
}

/// R-1 has one proposal declined as a duplicate; R-2 has one declined with a note and one open.
async fn setup(fixture: &Fixture) -> Declined {
    fixture.space().await;
    list_arrivals(&fixture.state, &fixture.agent, None)
        .await
        .unwrap();
    let owner = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let entry = publish(fixture).await;
    let task = fixture.task("Record a guide").await;
    checkpoint(fixture, &fixture.state, &task).await;
    let of = Some(entry.key.as_str());
    let single = submit(fixture, &task, &["First"]).await;
    let reason = (DeclineReason::Duplicate, of, None);
    let declined = decline(&fixture.state, &owner, (&single, 0), reason).await;
    declined.unwrap();
    let batch = submit(fixture, &task, &["Second", "Third"]).await;
    let reason = (DeclineReason::Duplicate, of, Some(NOTE));
    let declined = decline(&fixture.state, &owner, (&batch, 0), reason).await;
    declined.unwrap();
    Declined {
        owner,
        task,
        entry,
        batch,
    }
}

async fn publish(fixture: &Fixture) -> KnowledgeEntry {
    let entry = new_entry("Guide").unwrap();
    let written = fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await;
    direct_entry(written.unwrap()).unwrap().entry
}

async fn submit(fixture: &Fixture, task: &CreatedTask, names: &[&str]) -> SubmittedPersonRequest {
    let contents = names.iter().map(|name| create(name).unwrap()).collect();
    let source = PersonRequestSource::Task(target(task));
    fixture
        .state
        .run_write(async |write| {
            submit_person_requests(write, &fixture.agent, source, contents).await
        })
        .await
        .unwrap()
        .remove(0)
}

async fn decline(
    state: &LibraryState,
    caller: &Caller,
    (submitted, index): (&SubmittedPersonRequest, usize),
    (reason, of, note): (DeclineReason, Option<&str>, Option<&str>),
) -> Result<PersonRequestWrite, PersonRequestError> {
    let of = of.map(|of| KnowledgeTarget::from_reference(of.to_owned()).unwrap());
    let rejection = PersonRequestRejection::new(
        submitted_hash(submitted, index),
        Some(reason),
        of,
        note.map(str::to_owned),
    )?;
    let proposal = &submitted.proposal_ids[index];
    state
        .run_write(async |write| {
            reject_person_request(write, caller, SPACE, proposal, rejection).await
        })
        .await
}

fn refused_state(fixture: &Fixture, target: String, agent_only: bool) -> LibraryState {
    fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target,
            agent_only,
        })),
        ..Gates::default()
    })
}

async fn erase_entry(fixture: &Fixture, entry: &KnowledgeEntry) {
    let scope = Scope {
        kind: ScopeKind::Record,
        id: uid(&entry.id),
    };
    tombstone(fixture, space_id(fixture).await, scope).await;
}

/// `outlined` counts the requests, of R-1 and R-2, that the task outline shows.
async fn assert_reads(
    state: &LibraryState,
    caller: &Caller,
    declined: &Declined,
    (named, outlined): (Option<&KnowledgeEntry>, usize),
) {
    let single = read_person_request(state, caller, SPACE, "R-1")
        .await
        .unwrap();
    let filters = PersonRequestFilters::new(None, None).unwrap();
    let listed = list_person_requests(state, caller, SPACE, page(), filters)
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 2);
    let mut items = listed.items;
    items.push(*single.details);
    let filters = WaitingRequestFilters::default();
    let waiting = if caller.is_agent() {
        let waiting = list_agent_waiting_requests(state, caller, page(), filters).await;
        let items = waiting.unwrap().items.into_iter();
        items.filter_map(|item| item.request).collect()
    } else {
        let (inbox, place) = (InboxRequestFilters::default(), InboxPlace::default());
        let inbox = list_inbox_requests(state, caller, page(), inbox, place)
            .await
            .unwrap();
        assert_eq!(inbox.items.len(), 2);
        items.extend(inbox.items.into_iter().map(|item| item.request));
        let waiting = list_waiting_requests(state, caller, page(), filters, None).await;
        waiting.unwrap().items
    };
    assert_eq!(waiting.len(), 1);
    items.extend(waiting);
    let input = TaskOutlineInput::builder().build();
    let outline = read_task_outline(state, caller, SPACE, &declined.task.key, input)
        .await
        .unwrap();
    let mut shown = outline.header.unwrap().proposals;
    shown.extend(
        outline
            .objects
            .into_iter()
            .filter_map(|object| match object.content {
                TaskOutlineContent::Outcome(request) => Some(*request),
                _ => None,
            }),
    );
    let count = shown.len();
    items.extend(shown.into_iter().map(|request| *request.details));
    for item in &items {
        assert_declined(item, named);
    }
    assert_eq!(count, outlined);
}

fn assert_declined(item: &PersonRequestListItem, named: Option<&KnowledgeEntry>) {
    let label = named.map_or_else(
        || "Duplicate".to_owned(),
        |entry| format!("Duplicate of {}", entry.path),
    );
    // Only R-1 has one proposal: it has no note, and its decline is the request's outcome.
    let single = item.proposals.len() == 1;
    let words = if single {
        label
    } else {
        format!("{label}: {NOTE}")
    };
    let declined = item
        .proposals
        .iter()
        .find(|proposal| proposal.decline_reason == Some(DeclineReason::Duplicate))
        .unwrap();
    assert_eq!(declined.reject_reason.as_deref(), Some(words.as_str()));
    let of = declined.decline_duplicate_of.as_ref();
    assert_eq!(
        of.map(|of| (&of.path, &of.key, &of.id)),
        named.map(|entry| (&entry.path, &entry.key, &entry.id))
    );
    if single {
        assert_eq!(item.resolution.as_ref().unwrap().outcome, words);
    }
}

#[tokio::test]
async fn list_feed_words_decline_as_request_does() {
    with_postgres(assert_feed_decline_wording).await;
    with_sqlite(async |fixture, _| assert_feed_decline_wording(fixture).await).await;
}

async fn assert_feed_decline_wording(fixture: &Fixture) {
    let declined = setup(fixture).await;
    let task = fixture.task("Extra proposals").await;
    checkpoint(fixture, &fixture.state, &task).await;
    let plain = submit(fixture, &task, &["Plain"]).await;
    decline(
        &fixture.state,
        &declined.owner,
        (&plain, 0),
        (DeclineReason::NotTrue, None, None),
    )
    .await
    .unwrap();
    let noted = submit(fixture, &task, &["Noted"]).await;
    decline(
        &fixture.state,
        &declined.owner,
        (&noted, 0),
        (DeclineReason::NotTrue, None, Some("Already covered")),
    )
    .await
    .unwrap();
    let ids = [
        plain.person_request.details.id.as_str(),
        noted.person_request.details.id.as_str(),
    ];
    for id in ids {
        index_resolved(fixture, id).await;
    }
    let dup_id = uid_str_of_r1(fixture, &declined.owner).await;
    index_resolved(fixture, &dup_id).await;
    assert_decline_feed_matches_request(
        &fixture.state,
        &declined.owner,
        "R-1",
        "Duplicate of Guide",
    )
    .await;
    assert_decline_feed_matches_request(&fixture.state, &declined.owner, "R-3", "Not true").await;
    assert_decline_feed_matches_request(
        &fixture.state,
        &declined.owner,
        "R-4",
        "Not true: Already covered",
    )
    .await;
    let refused = refused_state(fixture, declined.entry.id.clone(), false);
    assert_decline_feed_matches_request(&refused, &declined.owner, "R-1", "Duplicate").await;
}

async fn uid_str_of_r1(fixture: &Fixture, owner: &Caller) -> String {
    read_person_request(&fixture.state, owner, SPACE, "R-1")
        .await
        .unwrap()
        .details
        .id
}

async fn assert_decline_feed_matches_request(
    state: &LibraryState,
    owner: &Caller,
    key: &str,
    expected: &str,
) {
    let request = read_person_request(state, owner, SPACE, key).await.unwrap();
    let outcome = request
        .details
        .resolution
        .as_ref()
        .unwrap()
        .outcome
        .as_str();
    assert_eq!(outcome, expected);
    let page = list_feed(
        state,
        owner,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let text = page
        .items
        .iter()
        .flat_map(|card| &card.lines)
        .find(|line| {
            line.records
                .iter()
                .any(|record| record.id == request.details.id)
        })
        .unwrap()
        .text
        .as_str();
    assert!(
        text.starts_with("Declined ") && text.ends_with(&format!(" · {outcome}")),
        "{text}"
    );
}

#[tokio::test]
async fn list_feed_and_request_name_closing_decision_when_times_tie() {
    with_postgres(assert_tied_closing_decision).await;
    with_sqlite(async |fixture, _| assert_tied_closing_decision(fixture).await).await;
}

async fn index_resolved(fixture: &Fixture, request_id: &str) {
    let resolved = request_event(fixture, request_id, "request.resolved").await;
    index_change_at(fixture, &resolved, resolved.occurred_at)
        .await
        .unwrap();
}

async fn assert_tied_closing_decision(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Record guides").await;
    checkpoint(fixture, &fixture.state, &task).await;
    let batch = submit(fixture, &task, &["First", "Second"]).await;
    let proposals = &batch.person_request.details.proposals;
    let (first, second) = (&proposals[0], &proposals[1]);
    let reason = DeclineReason::NotNeeded;
    let rejection = PersonRequestRejection::new(second.hash.clone(), Some(reason), None, None);
    let rejection = rejection.unwrap();
    let run = &fixture.state;
    run.run_write(async |w| {
        reject_person_request(w, &fixture.person, SPACE, &second.id, rejection).await
    })
    .await
    .unwrap();
    let approval = (first.hash.clone(), None);
    run.run_write(async |w| {
        approve_person_request(w, &fixture.person, SPACE, &first.id, approval).await
    })
    .await
    .unwrap();
    let request_id = &batch.person_request.details.id;
    let tied = DateTime::from_timestamp_millis(Utc::now().timestamp_millis()).unwrap();
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_knowledge_proposal"))
                .value(Alias::new("decided_at"), tied)
                .and_where(Expr::col(Alias::new("request_id")).eq(uid(request_id)))
                .to_owned(),
        )
        .await
        .unwrap();
    index_resolved(fixture, request_id).await;
    let request = read_person_request(run, &fixture.person, SPACE, request_id)
        .await
        .unwrap();
    assert_eq!(request.details.resolution.unwrap().outcome, "Approved");
    let feed = FeedPosition::default();
    let page = list_feed(run, &fixture.person, "team", FeedFilters::default(), feed)
        .await
        .unwrap();
    assert_eq!(page.items[0].lines[0].text, "Approved First");
}
