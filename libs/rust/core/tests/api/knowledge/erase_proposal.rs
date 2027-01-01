use lorebay_core::{
    Caller, EraseKnowledgeInput, KnowledgeError, LibraryState, PersonRequestFilters,
    PersonRequestRevision, PersonRequestStatus, ProposalRevisionsTarget, RemovalConfirmation,
    list_person_requests, list_request_revisions, read_person_request_by_proposal_id,
    revise_person_request,
};
use serde_json::Value;

use crate::helpers::{Fixture, SPACE, confirm_erase_knowledge, page, with_postgres, with_sqlite};
use crate::person_requests::relays::decline;

pub(super) async fn erase_declined(f: &Fixture, id: &str) {
    let (before, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    let request = &before.details.id;
    f.state
        .run_write(async |w| {
            revise_person_request(
                w,
                &f.agent,
                SPACE,
                request,
                PersonRequestRevision {
                    goal: None,
                    proposal_id: id.into(),
                    changes: None,
                    rationale: Some("Private rationale".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    decline(&f.state, &f.person, SPACE, request).await;
    let (decided, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    let name = &decided
        .details
        .proposals
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .proposed_title;
    erase_text(&f.state, &f.person, (id, name)).await.unwrap();
    assert_erased_readback(f, id, request).await;
}

async fn assert_erased_readback(f: &Fixture, id: &str, request: &str) {
    let (after, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    let erased = after.details.proposals.iter().find(|p| p.id == id).unwrap();
    assert_eq!(erased.status, PersonRequestStatus::Rejected);
    assert!(
        erased
            .erased
            .as_ref()
            .unwrap()
            .words()
            .english()
            .contains("Change erased by")
    );
    assert!(erased.hash.is_empty() && erased.proposed_title.is_empty());
    assert!(erased.decisions.is_empty());
    let value = serde_json::to_value(erased).unwrap();
    for key in [
        "new_content",
        "new_summary",
        "new_path",
        "new_name",
        "rationale",
    ] {
        assert!(value.get(key).is_none_or(Value::is_null), "{key}: {value}");
    }
    let revisions = list_request_revisions(
        &f.state,
        &f.person,
        ProposalRevisionsTarget {
            space: SPACE,
            request,
            proposal_id: Some(id),
        },
        page(),
    )
    .await
    .unwrap();
    assert!(revisions.items.is_empty());
    let listed = list_person_requests(
        &f.state,
        &f.person,
        SPACE,
        page(),
        PersonRequestFilters::new(None, None).unwrap(),
    )
    .await
    .unwrap();
    let child = listed
        .items
        .iter()
        .flat_map(|r| &r.proposals)
        .find(|p| p.id == id)
        .unwrap();
    assert!(child.erased.is_some());
}

#[tokio::test]
async fn erase_proposal_refuses_open_proposal_and_wrong_name_without_change() {
    with_sqlite(async |f, _| refuses(f).await).await;
    with_postgres(refuses).await;
}

async fn refuses(f: &Fixture) {
    f.space().await;
    let id = &super::submit_comment_proposals(f).await[0];
    let (before, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    let name = &before.details.proposals[0].proposed_title;
    assert_eq!(
        erase_text(&f.state, &f.person, (id, name))
            .await
            .unwrap_err()
            .code(),
        "knowledge.proposal_open"
    );
    let (after, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&after).unwrap()
    );
    decline(&f.state, &f.person, SPACE, &after.details.id).await;
    let (before, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    assert_eq!(
        erase_text(&f.state, &f.person, (id, "Wrong name"))
            .await
            .unwrap_err()
            .code(),
        "knowledge.confirm_mismatch"
    );
    let (after, _) = read_person_request_by_proposal_id(&f.state, &f.person, id)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(&before).unwrap(),
        serde_json::to_value(&after).unwrap()
    );
}

pub(crate) async fn erase_text(
    state: &LibraryState,
    caller: &Caller,
    (id, name): (&str, &str),
) -> Result<uuid::Uuid, KnowledgeError> {
    state
        .run_write(async |w| {
            confirm_erase_knowledge(
                w,
                caller,
                SPACE,
                EraseKnowledgeInput {
                    version: None,
                    target: None,
                    proposal: Some(id.into()),
                    confirm: RemovalConfirmation::Preview,
                    name: Some(name.into()),
                },
            )
            .await
            .map(|result| result.entry_id)
        })
        .await
}
