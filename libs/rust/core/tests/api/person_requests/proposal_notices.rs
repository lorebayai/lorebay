use lorebay_core::{
    DeclineReason, Event, FactsReader, KnowledgeTarget, NotificationObjectKind,
    NotificationReadCandidate, NotificationReadDecision, PersonRequestContent,
    PersonRequestRejection, PersonRequestSource, ProposalFacts, VersionedKnowledgeTarget,
    approve_person_request, create_knowledge_entry, delete_knowledge_entry, moment_facts,
    read_notifications_in, reject_person_request, submit_person_requests,
};
use lorebay_storage::{ErasureCause, Scope, ScopeKind};
use uuid::Uuid;

use super::super::helpers::{
    Fixture, SPACE, target, uid, wait_for_events, with_postgres, with_sqlite,
};
use super::super::pins::{mark_content, space_id};
use super::super::task_outline::checkpoint;
use super::knowledge_proposals::{change_summary, summary_change};
use super::writes::{create, direct_entry, new_entry, submitted_hash};

#[tokio::test]
async fn read_notifications_names_nothing_of_a_proposal_once_erased() {
    with_postgres(async |fixture| assert_gone(fixture, ErasureCause::Erasure).await).await;
    with_sqlite(async |fixture, _| assert_gone(fixture, ErasureCause::Erasure).await).await;
}

#[tokio::test]
async fn read_notifications_still_names_a_proposal_once_removed() {
    with_postgres(assert_kept_when_removed).await;
    with_sqlite(async |fixture, _| assert_kept_when_removed(fixture).await).await;
}

#[tokio::test]
async fn read_notifications_names_the_entry_an_approved_proposal_removed() {
    with_postgres(assert_approved_removal).await;
    with_sqlite(async |fixture, _| assert_approved_removal(fixture).await).await;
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
async fn proposal_notices_keep_no_entry_title_with_their_moment() {
    with_postgres(assert_no_title_kept).await;
    with_sqlite(async |fixture, _| assert_no_title_kept(fixture).await).await;
}

/// One decided proposal: its event, and the IDs of the proposal, its request and its entry.
struct Decided {
    event: Event,
    proposal: Uuid,
    request: Uuid,
    entry: Uuid,
}

#[derive(Debug, Default, PartialEq)]
struct NoticeWords {
    title: Option<String>,
    proposal: Option<ProposalFacts>,
}

async fn assert_gone(fixture: &Fixture, cause: ErasureCause) {
    let (decided, _) = mark_each_part(fixture, cause).await;

    for (decided, words) in decided.iter().zip(read(fixture, &decided).await) {
        assert_eq!(words, NoticeWords::default(), "{}", decided.event.kind);
    }
}

async fn assert_kept_when_removed(fixture: &Fixture) {
    let (decided, before) = mark_each_part(fixture, ErasureCause::Removal).await;

    assert_eq!(read(fixture, &decided).await, before);
}

/// Marks one declined proposal, another's request, a third's entry and an approved one's entry,
/// and returns what each notice said before.
async fn mark_each_part(
    fixture: &Fixture,
    cause: ErasureCause,
) -> (Vec<Decided>, Vec<NoticeWords>) {
    fixture.space().await;
    let mut decided = Vec::new();
    for name in ["First", "Second", "Third"] {
        decided.push(decide(fixture, name, Some(DeclineReason::NotNeeded)).await);
    }
    decided.push(decide(fixture, "Fourth", None).await);
    let before = read(fixture, &decided).await;
    for words in &before {
        assert!(words.title.is_some());
    }
    assert_eq!(
        before[0].proposal,
        Some(ProposalFacts::Declined {
            why: "Not needed".into()
        })
    );
    assert_eq!(
        before[3].proposal,
        Some(ProposalFacts::Approved {
            path: "Fourth".into()
        })
    );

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

async fn assert_approved_removal(fixture: &Fixture) {
    fixture.space().await;
    let entry = new_entry("Guide").unwrap();
    let written = fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await;
    let entry = direct_entry(written.unwrap()).unwrap().entry;
    let target = KnowledgeTarget::from_reference(entry.id).unwrap();
    let removal = PersonRequestContent::Delete {
        target: VersionedKnowledgeTarget::new(target, 1).unwrap(),
        rationale: Some("Improve the guide".to_owned()),
    };

    let approved = [settle(fixture, "First", vec![removal], None).await];

    assert_eq!(
        read(fixture, &approved).await,
        [NoticeWords {
            title: Some("Guide".into()),
            proposal: None
        }]
    );
}

async fn assert_no_title_kept(fixture: &Fixture) {
    fixture.space().await;
    let approved = decide(fixture, "First", None).await;
    let entry = new_entry("Guide").unwrap();
    let written = fixture
        .state
        .run_write(async |write| create_knowledge_entry(write, &fixture.person, SPACE, entry).await)
        .await;
    let entry = direct_entry(written.unwrap()).unwrap().entry;
    let task = fixture.task("Second").await;
    checkpoint(fixture, &fixture.state, &task).await;
    let source = PersonRequestSource::Task(target(&task));
    let change = summary_change(&entry.key, "Theirs").unwrap();
    fixture
        .state
        .run_write(async |write| {
            submit_person_requests(write, &fixture.agent, source, vec![change]).await
        })
        .await
        .unwrap();
    // The person's edit of the same words leaves the agent's proposal out of date.
    change_summary(fixture, &fixture.person, &entry.key, 1, "Ours")
        .await
        .unwrap();
    let out_of_date = |event: &Event| event.kind == "knowledge.out_of_date";
    let events = wait_for_events(&fixture.database, 1, out_of_date)
        .await
        .unwrap();
    let stale = events.into_iter().find(out_of_date).unwrap();

    let reader = FactsReader::Audit {
        tenant_id: uid(&fixture.person.tenant_id),
    };
    let ids = [approved.event.id, stale.id];
    let facts = moment_facts(&fixture.database, &reader, &ids)
        .await
        .unwrap();

    for (event, entry) in ids.into_iter().zip([approved.entry, uid(&entry.id)]) {
        let kept = facts.get(&event).and_then(|names| names.get(&entry));
        assert_eq!(kept, None);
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
    assert_eq!(
        before.proposal,
        Some(ProposalFacts::Declined {
            why: "Duplicate of Guide".into()
        })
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
    assert_eq!(
        after.proposal,
        Some(ProposalFacts::Declined {
            why: "Duplicate".into()
        })
    );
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
    let this = |event: &Event| {
        event.kind == kind
            && (event_uuid(event, "request") == Some(request)
                || event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id == request))
    };
    let events = wait_for_events(&fixture.database, 1, this).await.unwrap();
    Decided {
        event: events.into_iter().find(this).unwrap(),
        proposal: uid(proposal),
        request,
        entry,
    }
}

fn event_uuid(event: &Event, key: &str) -> Option<Uuid> {
    event.metadata.get(key)?.as_str()?.parse().ok()
}

async fn read(fixture: &Fixture, decided: &[Decided]) -> Vec<NoticeWords> {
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
        .map(
            |Decided {
                 event,
                 request,
                 entry,
                 ..
             }| {
                match decisions.remove(&event.id) {
                    Some(NotificationReadDecision::Ready {
                        mut names,
                        proposal,
                        ..
                    }) => {
                        assert!(!names.contains_key(request));
                        let title = names.remove(
                            &event_uuid(event, "decision")
                                .filter(|_| event.kind == "knowledge.declined")
                                .unwrap_or(*entry),
                        );
                        NoticeWords { title, proposal }
                    }
                    _ => NoticeWords::default(),
                }
            },
        )
        .collect()
}
