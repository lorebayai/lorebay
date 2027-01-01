use std::env;

use lorebay_core::{
    ActorChannel, Caller, CommentRecordRef, CommentTarget, DeclineReason, DisplayNameChange,
    EraseKnowledgeInput, FileAt, FileDetailBody, FileVersion, KnowledgeChanges,
    KnowledgeMarkTarget, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewKnowledgeEntry,
    PersonRequest, PersonRequestContent, PersonRequestRejection, PersonRequestSource,
    PersonRequestStatus, PersonRequestTarget, RemovalConfirmation, RequestWords, SpaceRole,
    SubmittedPersonRequest, VersionedKnowledgeTarget, add_pin, approve_person_request,
    change_knowledge_entry, get_file_storage, mark_knowledge_up_to_date, not_me_request,
    read_person_request, read_space_file_detail, reject_person_request, submit_person_requests,
};
use lorebay_database::Database as RuntimeDatabase;
use lorebay_storage::{ErasureCause, Scope, ScopeKind, covering_tombstones};

use chrono::{Duration, Utc};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::json;
use uuid::Uuid;

use super::Snaps;
use crate::helpers::{
    Fixture, SPACE, add_test_comment, confirm_erase_knowledge, page, with_postgres, with_sqlite,
};
use crate::knowledge::create;
use crate::knowledge::erase_proposal::erase_text;
use crate::knowledge::files::attach_using_streams;
use crate::person_requests::approve;
use crate::person_requests::relays::{decline, relay_state};
use crate::person_requests::writes::{self, member, person};

#[tokio::test]
async fn erase_knowledge_keeps_duplicate_decision_after_clearing_relay_references() {
    with_sqlite(async |f, _| clears_references(f).await).await;
    with_postgres(clears_references).await;
}

async fn clears_references(f: &Fixture) {
    f.space().await;
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Private text")
        .await
        .unwrap();
    let pending = submit(f, vec![change(&entry.key)]).await;
    let (state, agent) = relay_state(f, Default::default());
    decline(&state, &agent, SPACE, &pending.person_request.details.id).await;
    relay_mark(&state, &agent, &entry.key).await;
    let duplicate = submit(
        f,
        vec![PersonRequestContent::Create {
            entry: NewKnowledgeEntry::new("Other".into(), None, "Summary".into(), "Draft".into())
                .unwrap(),
            rationale: Some("Add another guide".into()),
        }],
    )
    .await;
    let child = &duplicate.person_request.details.proposals[0];
    let rejection = PersonRequestRejection::new(
        child.hash.clone(),
        Some(DeclineReason::Duplicate),
        Some(KnowledgeTarget::from_reference(entry.key).unwrap()),
        None,
    )
    .unwrap();
    f.state
        .run_write(async |w| reject_person_request(w, &f.person, SPACE, &child.id, rejection).await)
        .await
        .unwrap();
    erase_entry(f, entry.id).await;
    let kept = read_person_request(
        &f.state,
        &f.person,
        SPACE,
        &duplicate.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(
        kept.details.proposals[0].status,
        PersonRequestStatus::Rejected
    );
    assert!(kept.details.proposals[0].decline_duplicate_of.is_none());
    assert_no_mark_relays(&f.database).await;
}

async fn relay_mark(state: &LibraryState, agent: &Caller, key: &str) {
    state
        .run_write(async |write| {
            mark_knowledge_up_to_date(
                write,
                agent,
                SPACE,
                vec![KnowledgeMarkTarget::new(
                    KnowledgeTarget::from_reference(key.to_owned()).unwrap(),
                    1,
                )],
                Some("Please mark guide up to date.".to_owned()),
            )
            .await
        })
        .await
        .unwrap();
}

async fn assert_no_mark_relays(db: &impl ConnectionTrait) {
    let mark_relays = db
        .query_all(
            &Query::select()
                .expr(Expr::val(1))
                .from(Alias::new("space_request_relay"))
                .and_where(Expr::col(Alias::new("operation")).eq("up_to_date_knowledge"))
                .to_owned(),
        )
        .await
        .unwrap();
    assert!(mark_relays.is_empty());
}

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

#[tokio::test]
async fn backup_restore_erasure_takes_back_not_me_only_on_erased_proposals() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    for sibling_hold in [None, Some(false), Some(true)] {
        with_sqlite(async |fix, _| {
            fix.space().await;
            let (_, mut snaps) = Snaps::setup(fix);
            let entry = create(&fix.state, &fix.person, "Guide", "Guide", "Original")
                .await
                .unwrap();
            let mut changes = vec![change(&entry.key)];
            if sibling_hold.is_some() {
                let kept = create(&fix.state, &fix.person, "Sibling", "Sibling", "Original")
                    .await
                    .unwrap();
                changes.push(change(&kept.key));
            }
            let pending = submit(fix, changes).await;
            let id = &pending.person_request.details.id;
            hold_decline(fix, &pending.person_request, sibling_hold == Some(true)).await;
            let (restored, state) = snaps.take(&fix.database).await;
            erase_entry(fix, entry.id).await;
            assert_eq!(snaps.replay(&restored).await, 1);
            expire_hold(restored.connection(), id).await;
            let after = read_person_request(&state, &fix.person, SPACE, id)
                .await
                .unwrap();
            let expected = if sibling_hold == Some(true) {
                PersonRequestStatus::Pending
            } else {
                PersonRequestStatus::Resolved
            };
            assert_eq!(after.details.status, expected);
            assert_eq!(
                after.details.proposals.len(),
                usize::from(sibling_hold.is_some())
            );
            assert_eq!(snaps.replay(&restored).await, 0);
        })
        .await;
    }
}

async fn hold_decline(fix: &Fixture, request: &PersonRequest, sibling_hold: bool) {
    let (state, agent) = relay_state(fix, Default::default());
    let mut children = request.details.proposals.iter().collect::<Vec<_>>();
    if !sibling_hold {
        children.reverse();
    }
    for child in children {
        let mut rejection =
            PersonRequestRejection::new(child.hash.clone(), None, None, None).unwrap();
        rejection.quote = Some("Please decline this change.".into());
        state
            .run_write(async |write| {
                reject_person_request(write, &agent, SPACE, &child.id, rejection).await
            })
            .await
            .unwrap();
    }
    let id = &request.details.id;
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fix.person.clone()
    };
    let decided = read_person_request(&state, &web, SPACE, id).await.unwrap();
    let decision = &decided
        .details
        .resolution
        .as_ref()
        .unwrap()
        .not_me
        .as_ref()
        .unwrap()
        .decision;
    let input = serde_json::from_value(json!({"decision":decision,"hold":true})).unwrap();
    state
        .run_write(async |write| {
            not_me_request(write, &web, PersonRequestTarget::Id(id), input).await
        })
        .await
        .unwrap();
}

async fn expire_hold(db: &impl ConnectionTrait, id: &str) {
    db.execute(
        &Query::update()
            .table(Alias::new("space_request_hold"))
            .value(
                Alias::new("deadline_at"),
                Utc::now() - Duration::seconds(15),
            )
            .and_where(Expr::col(Alias::new("request_id")).eq(Uuid::parse_str(id).unwrap()))
            .to_owned(),
    )
    .await
    .unwrap();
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
    erase_entry(fix, entry.id).await;
    let live = read_person_request(
        &fix.state,
        &fix.person,
        SPACE,
        &pending.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(live.details.proposals.len(), usize::from(sibling.is_some()));
    if sibling.is_none() {
        assert_eq!(live.details.status, PersonRequestStatus::Withdrawn);
        assert!(serde_json::to_value(&live.details.words).unwrap()["erased_at"].is_string());
    }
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

async fn erase_entry(fix: &Fixture, id: String) {
    fix.state
        .run_write(async |write| {
            confirm_erase_knowledge(
                write,
                &fix.person,
                SPACE,
                EraseKnowledgeInput {
                    version: None,
                    target: Some(KnowledgeTarget::from_reference(id).unwrap()),
                    proposal: None,
                    confirm: RemovalConfirmation::Preview,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn backup_restore_erased_version_restores_current_and_withdraws_proposal() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_sqlite(async |f, _| {
        f.space().await;
        let (_, mut snaps) = Snaps::setup(f);
        let target = revised_guide(f).await;
        let editor = person(f, "editor").await.unwrap();
        member(f, "editor", SpaceRole::Contributor).await.unwrap();
        let upload = attach_using_streams(f, &f.streams, editor, ("K-1", 2)).await;
        let KnowledgeWriteOutcome::Proposed(pending) = upload.outcome else {
            panic!("expected a proposal");
        };
        let (restored, state) = snaps.take(&f.database).await;
        let eraser = writes::person(f, "dana").await.unwrap();
        writes::member(f, "dana", SpaceRole::Owner).await.unwrap();
        let edits = KnowledgeChanges::edit_with_files(
            DisplayNameChange::Keep,
            Some("Rebased summary".into()),
            None,
            None,
        )
        .unwrap();
        f.state
            .run_write(async |w| {
                change_knowledge_entry(
                    w,
                    &f.person,
                    SPACE,
                    VersionedKnowledgeTarget::new(target.clone(), 2).unwrap(),
                    edits,
                )
                .await
            })
            .await
            .unwrap();
        erase_restored_version(f, &eraser, target.clone()).await;
        assert_eq!(snaps.replay(&restored).await, 1);
        erased_history_without_name(&state, &f.person, target).await;
        let after =
            read_person_request(&state, &f.person, SPACE, &pending.person_request.details.id)
                .await
                .unwrap();
        assert_eq!(after.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(
            after.details.proposals[0].status,
            PersonRequestStatus::Withdrawn
        );
        let storage = get_file_storage(&state, &f.person, SPACE).await.unwrap();
        assert_eq!(storage.total, 0);
        assert_eq!(snaps.replay(&restored).await, 0);
        let storage = get_file_storage(&state, &f.person, SPACE).await.unwrap();
        assert_eq!(storage.total, 0);
    })
    .await;
}

async fn erase_restored_version(f: &Fixture, eraser: &Caller, target: KnowledgeTarget) {
    f.state
        .run_write(async |w| {
            confirm_erase_knowledge(
                w,
                eraser,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target),
                    proposal: None,
                    version: Some(2),
                    confirm: RemovalConfirmation::Preview,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
}

async fn revised_guide(f: &Fixture) -> KnowledgeTarget {
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    let target = KnowledgeTarget::from_reference(entry.id).unwrap();
    let edits = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("Revised".into()),
        None,
    )
    .unwrap();
    f.state
        .run_write(async |w| {
            lorebay_core::change_knowledge_entry(
                w,
                &f.person,
                SPACE,
                VersionedKnowledgeTarget::new(target.clone(), 1).unwrap(),
                edits,
            )
            .await
        })
        .await
        .unwrap();
    target
}

async fn erased_history_without_name(
    state: &LibraryState,
    person: &Caller,
    target: KnowledgeTarget,
) {
    let history =
        lorebay_core::list_knowledge_versions(state, person, SPACE, target.clone(), page())
            .await
            .unwrap();
    let erased = history.items[0].erased.as_ref().unwrap();
    assert!(erased.at > 0);
    assert!(erased.by.is_none());
    let current = lorebay_core::read_knowledge_version(state, person, SPACE, target, 2)
        .await
        .unwrap();
    assert_eq!(
        (current.version, current.content.as_deref()),
        (Some(1), Some("Original"))
    );
    assert!(current.not_kept_notice.is_some());
}

#[tokio::test]
async fn backup_restore_keeps_proposal_text_erased_when_eraser_is_absent() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    for decided in [false, true] {
        with_sqlite(async |f, _| restore_proposal_text(f, decided).await).await;
    }
}

async fn restore_proposal_text(f: &Fixture, decided: bool) {
    f.space().await;
    let (_, mut snaps) = Snaps::setup(f);
    let pending = submit(
        f,
        vec![PersonRequestContent::Create {
            entry: NewKnowledgeEntry::new(
                "Private/path".into(),
                Some("Private title".into()),
                "Secret summary".into(),
                "Secret content".into(),
            )
            .unwrap(),
            rationale: Some("Private rationale".into()),
        }],
    )
    .await;
    let request = &pending.person_request.details.id;
    if decided {
        decline(&f.state, &f.person, SPACE, request).await;
    }
    let (restored, state) = snaps.take(&f.database).await;
    if !decided {
        decline(&f.state, &f.person, SPACE, request).await;
    }
    let owner = person(f, "dana").await.unwrap();
    member(f, "dana", SpaceRole::Owner).await.unwrap();
    let child = &pending.person_request.details.proposals[0];
    erase_text(&f.state, &owner, (&child.id, "Private title"))
        .await
        .unwrap();
    assert_eq!(snaps.replay(&restored).await, 1);
    let after = read_person_request(&state, &f.person, SPACE, request)
        .await
        .unwrap();
    let child = &after.details.proposals[0];
    assert_eq!(
        child.status,
        if decided {
            PersonRequestStatus::Rejected
        } else {
            PersonRequestStatus::Withdrawn
        }
    );
    let erased = child.erased.as_ref().unwrap();
    assert!(erased.by.is_none());
    assert!(erased.words().english().starts_with("Change erased ·"));
    for word in [
        "Private/path",
        "Private title",
        "Secret summary",
        "Secret content",
        "Private rationale",
    ] {
        assert!(!serde_json::to_string(&after).unwrap().contains(word));
    }
}

#[tokio::test]
async fn backup_restore_version_erasure_erases_pre_approval_proposal() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_sqlite(async |f, _| {
        f.space().await;
        let (_, mut snaps) = Snaps::setup(f);
        let entry = create(&f.state, &f.person, "Guide", "Summary", "Original")
            .await
            .unwrap();
        let editor = person(f, "editor").await.unwrap();
        member(f, "editor", SpaceRole::Contributor).await.unwrap();
        let upload = attach_using_streams(f, &f.streams, editor, (&entry.key, 1)).await;
        let at = FileAt {
            space: SPACE,
            file: &upload.file.as_ref().unwrap().id,
        };
        let FileDetailBody::Live(detail) = read_space_file_detail(&f.state, &f.person, at, None)
            .await
            .unwrap()
        else {
            panic!("expected a live file");
        };
        let KnowledgeWriteOutcome::Proposed(pending) = upload.outcome else {
            panic!("expected a proposal");
        };
        let request = &pending.person_request.details.id;
        let child = &pending.person_request.details.proposals[0];
        let (restored, state) = snaps.take(&f.database).await;
        approve(&f.state, &f.person, &child.id, child.hash.clone())
            .await
            .unwrap();
        erase_restored_version(
            f,
            &f.person,
            KnowledgeTarget::from_reference(entry.key).unwrap(),
        )
        .await;
        assert_eq!(snaps.replay(&restored).await, 1);
        let after = read_person_request(&state, &f.person, SPACE, request)
            .await
            .unwrap();
        assert_eq!(after.details.status, PersonRequestStatus::Withdrawn);
        assert!(after.details.proposals[0].erased.is_some());
        assert!(
            !serde_json::to_string(&after)
                .unwrap()
                .contains("evidence.txt")
        );
        let FileVersion::Live { id, .. } = &detail.versions[0] else {
            panic!("expected a live version");
        };
        assert_replayed_attachment_removed(&snaps, &restored, &state, (&f.person, id)).await;
    })
    .await;
}

#[tokio::test]
async fn backup_restore_version_erasure_fallback_purges_entry_scopes_and_pins() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_sqlite(async |f, _| fallback_purges_scopes(f).await).await;
}

async fn fallback_purges_scopes(f: &Fixture) {
    f.space().await;
    let (_, mut snaps) = Snaps::setup(f);
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    f.state
        .run_write(async |w| add_pin(w, &f.person, SPACE, (entry.key.as_str(), None), None).await)
        .await
        .unwrap();
    let pending = submit(f, vec![change(&entry.key)]).await;
    let request_id = Uuid::parse_str(&pending.person_request.details.id).unwrap();
    let proposal_id = Uuid::parse_str(&pending.person_request.details.proposals[0].id).unwrap();
    add_test_comment(
        f,
        CommentTarget {
            space: SPACE,
            record: CommentRecordRef::Proposal(&proposal_id.to_string()),
        },
    )
    .await;
    let (restored, state) = snaps.take(&f.database).await;
    let target = KnowledgeTarget::from_reference(entry.key).unwrap();
    revise_and_erase_v1(f, target).await;
    assert_eq!(snaps.replay(&restored).await, 1);
    snaps.drain(&restored).await;
    let entry_id = Uuid::parse_str(&entry.id).unwrap();
    let scopes = [entry_id, proposal_id, request_id].map(|id| Scope {
        kind: ScopeKind::Record,
        id,
    });
    assert_eq!(
        covering_tombstones(restored.connection(), &scopes)
            .await
            .unwrap()
            .len(),
        3
    );
    let after = read_person_request(&state, &f.person, SPACE, &request_id.to_string())
        .await
        .unwrap();
    assert!(matches!(
        after.details.words,
        Some(RequestWords::Proposal(words)) if words.erased_at.is_some()
    ));
}

async fn revise_and_erase_v1(f: &Fixture, target: KnowledgeTarget) {
    f.state
        .run_write(async |w| {
            lorebay_core::change_knowledge_entry(
                w,
                &f.person,
                SPACE,
                VersionedKnowledgeTarget::new(target.clone(), 1).unwrap(),
                KnowledgeChanges::new(
                    None,
                    DisplayNameChange::Keep,
                    None,
                    Some("Revised".into()),
                    None,
                )
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    f.state
        .run_write(async |w| {
            confirm_erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target),
                    proposal: None,
                    version: Some(1),
                    confirm: RemovalConfirmation::Preview,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
}

async fn assert_replayed_attachment_removed(
    snaps: &Snaps,
    restored: &RuntimeDatabase,
    state: &LibraryState,
    (person, id): (&Caller, &str),
) {
    let scope = Scope {
        kind: ScopeKind::Version,
        id: Uuid::parse_str(id).unwrap(),
    };
    let storage = get_file_storage(state, person, SPACE).await.unwrap();
    assert_eq!(storage.total, 0);
    let tombstones = covering_tombstones(restored.connection(), &[scope])
        .await
        .unwrap();
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].cause, ErasureCause::Removal);
    snaps.drain(restored).await;
    let storage = get_file_storage(state, person, SPACE).await.unwrap();
    assert_eq!(storage.total, 0);
    assert_eq!(snaps.replay(restored).await, 0);
    let storage = get_file_storage(state, person, SPACE).await.unwrap();
    assert_eq!(storage.total, 0);
}
