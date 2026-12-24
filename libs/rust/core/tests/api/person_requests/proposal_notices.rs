use std::collections::BTreeMap;

use lorebay_core::{
    DeclineReason, Event, KnowledgeTarget, NotificationObjectKind, NotificationReadCandidate,
    NotificationReadDecision, PersonRequestRejection, PersonRequestSource,
    VersionedKnowledgeTarget, approve_person_request, create_knowledge_entry,
    delete_knowledge_entry, read_notifications_in, reject_person_request, submit_person_requests,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, SPACE, target, uid, wait_for_events, with_postgres, with_sqlite,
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
async fn read_notifications_names_nothing_of_a_proposal_once_removed() {
    with_postgres(async |fixture| assert_gone(fixture, ErasureCause::Removal).await).await;
    with_sqlite(async |fixture, _| assert_gone(fixture, ErasureCause::Removal).await).await;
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

/// One decided proposal: its event, and the IDs of the proposal, its request and its entry.
struct Decided {
    event: Event,
    proposal: Uuid,
    request: Uuid,
    entry: Uuid,
}

/// Loses one declined proposal, another's request, a third's entry and an approved one's entry.
async fn assert_gone(fixture: &Fixture, cause: ErasureCause) {
    fixture.space().await;
    let mut decided = Vec::new();
    for name in ["First", "Second", "Third"] {
        decided.push(decide(fixture, name, Some(DeclineReason::NotNeeded)).await);
    }
    decided.push(decide(fixture, "Fourth", None).await);
    for names in read(fixture, &decided).await {
        assert!(!names.is_empty());
    }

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

    for (decided, names) in decided.iter().zip(read(fixture, &decided).await) {
        assert_eq!(names, Vec::<String>::new(), "{}", decided.event.kind);
    }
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
    let task = fixture.task(name).await;
    checkpoint(fixture, &fixture.state, &task).await;
    let source = PersonRequestSource::Task(target(&task));
    // Closing one's own request records no decline, so a second proposal stays open.
    let contents = [name.to_owned(), format!("{name} too")]
        .map(|name| create(&name).unwrap())
        .to_vec();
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

/// The IDs a notice's title and words are named under.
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
        .map(|Decided { event, .. }| {
            let names = match decisions.remove(&event.id) {
                Some(NotificationReadDecision::Ready { names, .. }) => names,
                _ => BTreeMap::new(),
            };
            let ids = title_and_words_ids(event);
            ids.iter().filter_map(|id| names.get(id).cloned()).collect()
        })
        .collect()
}
