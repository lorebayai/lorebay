use lorebay_core::{
    AllowAll, DeclineReason, Event, KnowledgeTarget, NewKnowledgeEntry, NotificationObjectKind,
    NotificationReadCandidate, NotificationReadDecision, PersonRequestContent,
    PersonRequestRejection, PersonRequestSource, ProposalFacts, RequestNotificationRead,
    VersionedKnowledgeTarget, approve_person_request, create_knowledge_entry,
    delete_knowledge_entry, read_notifications_in, reject_person_request, submit_person_requests,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, SPACE, notification_reads, target, uid, wait_for_events, with_postgres, with_sqlite,
};
use super::super::pins::{mark_content, space_id};
use super::super::task_outline::checkpoint;
use super::writes::{create, direct_entry, new_entry, submitted_hash};

#[tokio::test]
async fn read_notifications_names_nothing_of_a_proposal_once_erased() {
    with_postgres(async |fixture| assert_gone(fixture, ErasureCause::Erasure).await).await;
    with_sqlite(async |fixture, _| assert_gone(fixture, ErasureCause::Erasure).await).await;
}

#[tokio::test]
async fn read_notifications_names_nothing_of_a_proposal_once_deleted() {
    with_postgres(async |fixture| assert_gone(fixture, ErasureCause::Deletion).await).await;
    with_sqlite(async |fixture, _| assert_gone(fixture, ErasureCause::Deletion).await).await;
}

#[tokio::test]
async fn read_notifications_drops_the_path_of_a_removed_duplicate() {
    with_postgres(assert_removed_duplicate).await;
    with_sqlite(async |fixture, _| assert_removed_duplicate(fixture).await).await;
}

#[tokio::test]
async fn request_notifications_words_knowledge_proposal_with_its_rationale() {
    with_postgres(async |fixture| assert_rationale_words(fixture).await).await;
    with_sqlite(async |fixture, _| assert_rationale_words(fixture).await).await;
}

#[tokio::test]
async fn request_notifications_words_knowledge_proposal_with_rationale_of_change_still_waiting() {
    with_postgres(async |fixture| assert_waiting_words(fixture).await).await;
    with_sqlite(async |fixture, _| assert_waiting_words(fixture).await).await;
}

async fn assert_waiting_words(fixture: &Fixture) {
    fixture.space().await;
    let contents = vec![
        explained("Guide", "The guide is out of date"),
        explained("Checklist", "The checklist misses a step"),
    ];
    let approved_first = settle(fixture, "Guide", contents, None).await;

    let words = open_words(fixture, approved_first.request).await;

    assert_eq!(words, "The checklist misses a step");
}

fn explained(name: &str, rationale: &str) -> PersonRequestContent {
    let (name, summary) = (name.to_owned(), "Summary".to_owned());
    PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(name, None, summary, "Text".to_owned()).unwrap(),
        rationale: Some(rationale.to_owned()),
    }
}

async fn open_words(fixture: &Fixture, request: Uuid) -> String {
    let mut reads = notification_reads(fixture, (&AllowAll, &fixture.person), &[request])
        .await
        .unwrap();
    let Some(RequestNotificationRead::Open(facts)) = reads.remove(&request) else {
        panic!("the request is not open to its reader");
    };
    facts.words
}

async fn assert_rationale_words(fixture: &Fixture) {
    fixture.space().await;
    let content = explained("Guide", "The guide is out of date");
    let task = fixture.task("Guide").await;
    checkpoint(fixture, &fixture.state, &task).await;
    let source = PersonRequestSource::Task(target(&task));
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(write, &fixture.agent, source, vec![content]).await
        })
        .await
        .unwrap();
    let request = uid(&submitted[0].person_request.details.id);
    assert_eq!(
        open_words(fixture, request).await,
        "The guide is out of date"
    );
}

/// One decided proposal: its event, and the IDs of the proposal, its request and its entry.
struct Decided {
    event: Event,
    proposal: Uuid,
    request: Uuid,
    entry: Uuid,
}

async fn assert_gone(fixture: &Fixture, cause: ErasureCause) {
    let (decided, _) = mark_each_part(fixture, cause).await;

    for (decided, names) in decided.iter().zip(read(fixture, &decided).await) {
        assert_eq!(names, Vec::<String>::new(), "{}", decided.event.kind);
    }
}

/// Marks one declined proposal, another's request, a third's entry and an approved one's entry,
/// and returns what each notice said before.
async fn mark_each_part(
    fixture: &Fixture,
    cause: ErasureCause,
) -> (Vec<Decided>, Vec<Vec<String>>) {
    fixture.space().await;
    let mut decided = Vec::new();
    for name in ["First", "Second", "Third"] {
        decided.push(decide(fixture, name, Some(DeclineReason::NotNeeded)).await);
    }
    decided.push(decide(fixture, "Fourth", None).await);
    let before = read(fixture, &decided).await;
    for names in &before {
        assert!(!names.is_empty());
    }
    assert_eq!(before[3].get(1).map(String::as_str), Some("Fourth"));

    let space = space_id(fixture).await;
    let lost = [
        decided[0].proposal,
        decided[1].request,
        decided[2].entry,
        decided[3].entry,
    ];
    for id in lost {
        let scope = Scope {
            kind: ScopeKind::Record,
            id,
        };
        mark_content(fixture, space, scope, cause).await;
    }
    (decided, before)
}

async fn assert_removed_duplicate(fixture: &Fixture) {
    fixture.space().await;
    let entry = new_entry("Guide").unwrap();
    let written = fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await;
    let entry = direct_entry(written.unwrap()).unwrap().entry;
    let declined = [decide(fixture, "First", Some(DeclineReason::Duplicate)).await];
    let before = read(fixture, &declined).await.remove(0);
    assert!(
        before.contains(&"Duplicate of Guide".to_owned()),
        "{before:?}"
    );

    let target = KnowledgeTarget::from_reference(entry.id).unwrap();
    let target = VersionedKnowledgeTarget::new(target, 1).unwrap();
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(write, &fixture.person, SPACE, target).await
        })
        .await
        .unwrap();

    let after = read(fixture, &declined).await.remove(0);
    assert!(after.contains(&"Duplicate".to_owned()), "{after:?}");
}

/// The agent proposes an entry and its sponsor declines it, or approves it without a reason.
async fn decide(fixture: &Fixture, name: &str, decline: Option<DeclineReason>) -> Decided {
    // Closing one's own request records no decline, so a second proposal stays open.
    let contents = [name.to_owned(), format!("{name} too")]
        .map(|name| create(&name).unwrap())
        .to_vec();
    settle(fixture, name, contents, decline).await
}

/// Decides the first of the proposals the agent makes on a task.
async fn settle(
    fixture: &Fixture,
    name: &str,
    contents: Vec<PersonRequestContent>,
    decline: Option<DeclineReason>,
) -> Decided {
    let task = fixture.task(name).await;
    checkpoint(fixture, &fixture.state, &task).await;
    let source = PersonRequestSource::Task(target(&task));
    let submitted = fixture
        .state
        .run_write(async |write| {
            submit_person_requests(write, &fixture.agent, source, contents).await
        })
        .await
        .unwrap()
        .remove(0);
    let proposal = &submitted.proposal_ids[0];
    let hash = submitted_hash(&submitted, 0);
    let request = uid(&submitted.person_request.details.id);
    let entry = uid(&submitted.person_request.details.proposals[0].target.id);
    let person = &fixture.person;
    let kind = if let Some(reason) = decline {
        let duplicate = (reason == DeclineReason::Duplicate)
            .then(|| KnowledgeTarget::new(None, Some("K-1".to_owned())).unwrap());
        let rejection = PersonRequestRejection::new(hash, Some(reason), duplicate, None).unwrap();
        fixture
            .state
            .run_write(async |write| {
                reject_person_request(write, person, SPACE, proposal, rejection).await
            })
            .await
            .unwrap();
        "knowledge.declined"
    } else {
        fixture
            .state
            .run_write(async |write| {
                approve_person_request(write, person, SPACE, proposal, (hash, None)).await
            })
            .await
            .unwrap();
        "knowledge.approved"
    };
    let this = |event: &Event| event.kind == kind && title_and_words_ids(event).contains(&request);
    let events = wait_for_events(&fixture.database, 1, this).await.unwrap();
    Decided {
        event: events.into_iter().find(this).unwrap(),
        proposal: uid(proposal),
        request,
        entry,
    }
}

/// The record, decision and request IDs named by a notice event.
fn title_and_words_ids(event: &Event) -> Vec<Uuid> {
    let metadata = ["decision", "request"].into_iter().filter_map(|key| {
        let id = event.metadata.get(key)?.as_str()?;
        Uuid::parse_str(id).ok()
    });
    let record = event.refs.record.as_ref().map(|record| record.id);
    record.into_iter().chain(metadata).collect()
}

/// What each notice says of its proposal, as Core names it to the proposer.
async fn read(fixture: &Fixture, decided: &[Decided]) -> Vec<Vec<String>> {
    let candidates: Vec<_> = decided
        .iter()
        .map(|Decided { event, .. }| {
            let record = event.refs.record.as_ref().unwrap();
            NotificationReadCandidate::builder()
                .id(event.id)
                .agent_id(None)
                .event_id(Some(event.id))
                .kind(NotificationObjectKind::Notice)
                .refs(vec![(record.kind.clone(), record.id)])
                .space_id(event.refs.space_id)
                .type_key(event.kind.clone())
                .build()
        })
        .collect();
    let tenant = uid(&fixture.person.tenant_id);
    let person = uid(&fixture.person.person_id);
    let mut decisions =
        read_notifications_in(&fixture.database, Some(tenant), Some(person), &candidates)
            .await
            .unwrap();
    decided
        .iter()
        .map(|Decided { event, request, .. }| {
            let Some(NotificationReadDecision::Ready {
                names, proposal, ..
            }) = decisions.remove(&event.id)
            else {
                return Vec::new();
            };
            assert!(!names.contains_key(request));
            let mut words: Vec<_> = title_and_words_ids(event)
                .iter()
                .filter_map(|id| names.get(id).cloned())
                .collect();
            words.extend(proposal.map(|facts| match facts {
                ProposalFacts::Approved { path } => path,
                ProposalFacts::Declined { why } => why,
                ProposalFacts::TakenBack => "taken back".into(),
            }));
            words
        })
        .collect()
}
