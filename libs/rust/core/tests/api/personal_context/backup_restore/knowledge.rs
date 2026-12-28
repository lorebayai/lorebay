use std::env;

use lorebay_core::{
    DisplayNameChange, EraseKnowledgeInput, KnowledgeChanges, KnowledgeTarget, PersonRequest,
    PersonRequestContent, PersonRequestSource, PersonRequestStatus, SubmittedPersonRequest,
    VersionedKnowledgeTarget, approve_person_request, erase_knowledge, read_person_request,
    submit_person_requests,
};

use super::Snaps;
use crate::helpers::{Fixture, SPACE, with_sqlite};
use crate::knowledge::create;

#[tokio::test]
async fn backup_restore_erasure_withdraws_emptied_knowledge_request() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_sqlite(async |fix, _| {
        let after = restore_request(fix, None).await;
        assert_eq!(after.details.status, PersonRequestStatus::Withdrawn);
        assert!(after.details.proposals.is_empty());
        assert!(after.details.waits_on.is_none());
        assert_eq!(after.details.cause.as_deref(), Some("knowledge_erased"));
    })
    .await;
}

#[tokio::test]
async fn backup_restore_erasure_keeps_pending_sibling_proposal() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_sqlite(async |fix, _| {
        let after = restore_request(fix, Some(PersonRequestStatus::Pending)).await;
        assert_eq!(after.details.status, PersonRequestStatus::Pending);
        assert_eq!(after.details.proposals.len(), 1);
        assert_eq!(
            after.details.proposals[0].new_summary.as_deref(),
            Some("Changed")
        );
        assert!(after.details.waits_on.is_some());
    })
    .await;
}

#[tokio::test]
async fn backup_restore_erasure_resolves_request_with_decided_sibling() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_sqlite(async |fix, _| {
        let after = restore_request(fix, Some(PersonRequestStatus::Resolved)).await;
        assert_eq!(after.details.status, PersonRequestStatus::Resolved);
        assert_eq!(after.details.proposals.len(), 1);
        assert_eq!(
            after.details.proposals[0].status,
            PersonRequestStatus::Approved
        );
        assert!(after.details.waits_on.is_none());
        assert_eq!(after.decided_by.as_deref(), Some("alice"));
    })
    .await;
}

async fn restore_request(fix: &Fixture, sibling: Option<PersonRequestStatus>) -> PersonRequest {
    fix.space().await;
    let (_, mut snaps) = Snaps::setup(fix);
    let entry = create(&fix.state, &fix.person, "Guide", "Guide", "Original")
        .await
        .unwrap();
    let mut changes = vec![change(&entry.key)];
    if sibling.is_some() {
        let kept = create(&fix.state, &fix.person, "Sibling", "Sibling", "Original")
            .await
            .unwrap();
        changes.push(change(&kept.key));
    }
    let pending = submit(fix, changes).await;
    if sibling == Some(PersonRequestStatus::Resolved) {
        approve_sibling(fix, &pending).await;
    }
    let (restored, state) = snaps.take(&fix.database).await;
    fix.state
        .run_write(async |write| {
            erase_knowledge(
                write,
                &fix.person,
                SPACE,
                EraseKnowledgeInput {
                    target: KnowledgeTarget::from_reference(entry.id.clone()).unwrap(),
                    confirm: true,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&restored).await, 1);
    let after = read_person_request(
        &state,
        &fix.person,
        SPACE,
        &pending.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(snaps.replay(&restored).await, 0);
    after
}

async fn submit(fix: &Fixture, changes: Vec<PersonRequestContent>) -> SubmittedPersonRequest {
    fix.state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &fix.agent,
                PersonRequestSource::Space(SPACE),
                changes,
            )
            .await
        })
        .await
        .unwrap()
        .pop()
        .unwrap()
}

fn change(key: &str) -> PersonRequestContent {
    PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(
            KnowledgeTarget::from_reference(key.to_owned()).unwrap(),
            1,
        )
        .unwrap(),
        changes: KnowledgeChanges::new(
            None,
            DisplayNameChange::Keep,
            Some("Changed".into()),
            None,
            None,
        )
        .unwrap(),
        rationale: Some("Improve the guide".into()),
    }
}

async fn approve_sibling(fix: &Fixture, pending: &SubmittedPersonRequest) {
    let child = &pending.person_request.details.proposals[1];
    fix.state
        .run_write(async |write| {
            approve_person_request(
                write,
                &fix.person,
                SPACE,
                &child.id,
                (child.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
}
