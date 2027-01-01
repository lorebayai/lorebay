use lorebay_core::{
    ApproveRequestOutcome, AskControlOperation, Caller, CommentRecordRef, CommentTarget,
    DisplayNameChange, EraseKnowledgeInput, EraseKnowledgeResult, KnowledgeChanges, KnowledgeError,
    KnowledgeInputError, KnowledgeProposalFilters, KnowledgeTarget, LibraryState,
    NewKnowledgeEntry, NotMeKnowledgeInput, PersonRequestContent, PersonRequestRevision,
    PersonRequestSource, PersonRequestStatus, ProposalRevisionsTarget, REQUEST_WITHDRAWN,
    RemovalConfirmation, RequestWords, SpaceRole, VersionedKnowledgeTarget, approve_person_request,
    ask_control_operation, delete_knowledge_entry, deliver_ordinary_arrivals, erase_knowledge,
    knowledge_version_kept, list_arrivals, list_comments, list_knowledge_proposals,
    list_knowledge_rules, list_knowledge_versions, list_request_revisions, not_me_knowledge,
    read_knowledge_entry, read_knowledge_version, read_person_request, revise_person_request,
    roll_back_knowledge_entry, rule_knowledge, submit_person_request, submit_person_requests,
};

use super::files::attach;
use super::{change, create, target};
use crate::helpers::{
    Fixture, SPACE, add_test_comment, browser, confirm_erase_knowledge, page, wait_for_events,
    with_postgres, with_sqlite,
};
use crate::person_requests::control_changes::approve;
use crate::person_requests::relays::relay_state;
use crate::person_requests::writes::{member, person};

#[tokio::test]
async fn erase_version_keeps_history_and_opens_current_text() {
    with_sqlite(async |f, _| keeps_history(f).await).await;
    with_postgres(keeps_history).await;
}

async fn keeps_history(f: &Fixture) {
    seed(f).await;
    erase(f, 2).await.unwrap();
    let history = list_knowledge_versions(&f.state, &f.person, SPACE, target().unwrap(), page())
        .await
        .unwrap();
    let erased = history.items.iter().find(|row| row.version == 2).unwrap();
    assert!(history.items[0].previous_path.is_none());
    assert!(history.items[0].previous_name.is_none());
    assert_eq!(
        erased.erased.as_ref().unwrap().by.as_ref().unwrap().id,
        f.person.person_id
    );
    let current = read_knowledge_version(&f.state, &f.person, SPACE, target().unwrap(), 2)
        .await
        .unwrap();
    assert_eq!(current.content.as_deref(), Some("Third"));
    assert!(current.not_kept_notice.is_some());
    assert!(
        !knowledge_version_kept(&f.state, &f.person, &current, Some(2))
            .await
            .unwrap()
    );
    assert!(matches!(erase(f, 2).await, Err(KnowledgeError::NotFound)));
    let rollback = f
        .state
        .run_write(async |w| {
            roll_back_knowledge_entry(
                w,
                &f.person,
                SPACE,
                VersionedKnowledgeTarget::new(target().unwrap(), 3).unwrap(),
                2,
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(
        rollback,
        KnowledgeError::Input(KnowledgeInputError::RollbackVersion)
    ));
}

#[tokio::test]
async fn erase_current_version_restores_text_and_keeps_version_numbers() {
    with_sqlite(async |f, _| restores_current(f).await).await;
    with_postgres(restores_current).await;
}

async fn restores_current(f: &Fixture) {
    seed(f).await;
    erase(f, 3).await.unwrap();
    let current = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(
        (current.version, current.content.as_deref()),
        (Some(2), Some("Second"))
    );
    let next = change(&f.state, &f.person, Some("Fourth"), None, 2)
        .await
        .unwrap();
    assert_eq!(next.version, Some(4));
    assert_eq!(next.summary.as_deref(), Some("Second summary"));
}

#[tokio::test]
async fn approval_after_current_version_erasure_keeps_writer() {
    with_sqlite(async |f, _| approval_keeps_writer(f).await).await;
    with_postgres(approval_keeps_writer).await;
}

async fn approval_keeps_writer(f: &Fixture) {
    seed(f).await;
    erase(f, 3).await.unwrap();
    let pending = f
        .state
        .run_write(async |w| {
            submit_person_request(
                w,
                &f.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(target().unwrap(), 2).unwrap(),
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        None,
                        Some("Fourth".into()),
                        None,
                    )
                    .unwrap(),
                    rationale: Some("Clarify the retained guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let proposal = &pending.person_request.details.proposals[0];
    f.state
        .run_write(async |w| {
            approve_person_request(
                w,
                &browser(&f.person),
                SPACE,
                &pending.proposal_ids[0],
                (proposal.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
    let current = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(current.version, Some(4));
    let provenance = current.provenance.unwrap();
    let writer = provenance.written_by.unwrap();
    assert_eq!(writer.person.id, f.person.person_id);
    assert_eq!(
        writer.agent.unwrap().id,
        f.agent.agent_id().unwrap().to_string()
    );
    assert!(provenance.mark.is_some());
    assert_erased_proposal_baseline(f, &pending.person_request.details.id).await;
}

async fn assert_erased_proposal_baseline(f: &Fixture, request: &str) {
    erase(f, 2).await.unwrap();
    let request = read_person_request(&f.state, &f.person, SPACE, request)
        .await
        .unwrap();
    let Some(RequestWords::Proposal(words)) = request.details.words else {
        panic!("expected proposal words");
    };
    assert!(
        words.proposals[0].difference.is_empty(),
        "{:?}",
        words.proposals[0].difference
    );
}

#[tokio::test]
async fn erase_base_keeps_decided_removal_difference() {
    with_sqlite(async |f, _| keeps_decided_removal_difference(f).await).await;
    with_postgres(keeps_decided_removal_difference).await;
}

async fn keeps_decided_removal_difference(f: &Fixture) {
    seed(f).await;
    set_rule(f, &f.person, "K-1", 3, true).await;
    let pending = f
        .state
        .run_write(async |w| {
            submit_person_request(
                w,
                &f.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Delete {
                    target: VersionedKnowledgeTarget::new(target().unwrap(), 4).unwrap(),
                    rationale: Some("Outdated".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let proposal = &pending.person_request.details.proposals[0];
    f.state
        .run_write(async |w| {
            approve_person_request(
                w,
                &browser(&f.person),
                SPACE,
                &pending.proposal_ids[0],
                (proposal.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
    erase(f, 4).await.unwrap();
    let request = read_person_request(
        &f.state,
        &f.person,
        SPACE,
        &pending.person_request.details.id,
    )
    .await
    .unwrap();
    let Some(RequestWords::Proposal(words)) = request.details.words else {
        panic!("expected proposal words");
    };
    assert_eq!(
        words.proposals[0].difference,
        vec!["Removes Guide", "Takes off Rule"]
    );
    assert_eq!(words.proposals[0].removes_rule, Some(true));
}

#[tokio::test]
async fn erase_restored_version_keeps_later_removal_history() {
    with_sqlite(async |f, _| keeps_removal_history(f).await).await;
    with_postgres(keeps_removal_history).await;
}

async fn keeps_removal_history(f: &Fixture) {
    f.space().await;
    create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    f.state
        .run_write(async |w| {
            delete_knowledge_entry(
                w,
                &f.person,
                SPACE,
                VersionedKnowledgeTarget::new(target().unwrap(), 1).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    f.state
        .run_write(async |w| {
            roll_back_knowledge_entry(
                w,
                &f.person,
                SPACE,
                VersionedKnowledgeTarget::new(target().unwrap(), 2).unwrap(),
                1,
            )
            .await
        })
        .await
        .unwrap();
    erase(f, 3).await.unwrap();
    let current = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(current.version, Some(1));
    let removal = read_knowledge_version(&f.state, &f.person, SPACE, target().unwrap(), 2)
        .await
        .unwrap();
    assert_eq!(
        removal.kind,
        Some(lorebay_core::KnowledgeVersionKind::Deletion)
    );
    assert!(
        knowledge_version_kept(&f.state, &f.person, &current, Some(2))
            .await
            .unwrap()
    );
    let comments = lorebay_core::CommentTarget {
        space: SPACE,
        record: lorebay_core::CommentRecordRef::Entry(&current.key),
    };
    let added = add_test_comment(f, comments).await;
    let version = added.version.unwrap();
    assert_eq!((version.number, version.is_latest), (1, true));
    let read = lorebay_core::list_comments(&f.state, &f.person, comments, page())
        .await
        .unwrap();
    let version = read.items[0].version.unwrap();
    assert_eq!((version.number, version.is_latest), (1, true));
}

#[tokio::test]
async fn erase_only_content_version_erases_live_and_removed_entries() {
    for removed in [false, true] {
        with_sqlite(async |f, _| erases_only(f, removed).await).await;
        with_postgres(async |f| erases_only(f, removed).await).await;
    }
}

async fn erases_only(f: &Fixture, removed: bool) {
    f.space().await;
    create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    if removed {
        change(&f.state, &f.person, Some("Second"), None, 1)
            .await
            .unwrap();
        f.state
            .run_write(async |w| {
                delete_knowledge_entry(
                    w,
                    &f.person,
                    SPACE,
                    VersionedKnowledgeTarget::new(target().unwrap(), 2).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        let error = erase(f, 3).await.unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        erase(f, 2).await.unwrap();
    }
    let preview = f
        .state
        .run_write(async |w| {
            erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target().unwrap()),
                    proposal: None,
                    version: Some(1),
                    confirm: RemovalConfirmation::Preview,
                    name: None,
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(matches!(preview, KnowledgeError::EraseConfirm(preview) if preview.erases_entry));
    erase(f, 1).await.unwrap();
    assert!(matches!(
        list_knowledge_versions(&f.state, &f.person, SPACE, target().unwrap(), page()).await,
        Err(KnowledgeError::NotFound)
    ));
}

#[tokio::test]
async fn erase_version_keeps_rules_within_limit_as_plain_entry() {
    for current_rule in [false, true] {
        with_sqlite(async |f, _| rules_fallback(f, current_rule).await).await;
        with_postgres(async |f| rules_fallback(f, current_rule).await).await;
    }
}

async fn rules_fallback(f: &Fixture, current_rule: bool) {
    f.space().await;
    create(&f.state, &f.person, "Guide", "Summary", &"x".repeat(6000))
        .await
        .unwrap();
    set_rule(f, &f.person, "K-1", 1, true).await;
    change(&f.state, &f.person, Some("Short"), None, 2)
        .await
        .unwrap();
    let number = if current_rule {
        3
    } else {
        set_rule(f, &f.person, "K-1", 3, false).await;
        4
    };
    create(&f.state, &f.person, "Other", "Summary", &"x".repeat(5000))
        .await
        .unwrap();
    set_rule(f, &f.person, "K-2", 1, true).await;
    if !current_rule {
        erase(f, 3).await.unwrap();
    }
    if current_rule {
        approve_rule_erasure(f, number).await;
    } else {
        let result = erase(f, number).await.unwrap();
        assert!(result.notice.unwrap().english().contains("plain entry"));
    }
    let current = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(current.version, Some(2));
    assert!(!current.rule);
    let rules = list_knowledge_rules(&f.state, &f.person, SPACE, page())
        .await
        .unwrap();
    assert!(rules.page.items.iter().all(|row| row.key != "K-1"));
}

#[tokio::test]
async fn erase_version_withdraws_proposals_based_on_erased_text() {
    with_sqlite(async |f, _| withdraws_proposals(f).await).await;
    with_postgres(withdraws_proposals).await;
}

async fn withdraws_proposals(f: &Fixture) {
    seed(f).await;
    let pending = f
        .state
        .run_write(async |w| {
            submit_person_request(
                w,
                &f.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(target().unwrap(), 3).unwrap(),
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        Some("Proposed".into()),
                        None,
                        None,
                    )
                    .unwrap(),
                    rationale: Some("Clarify the guide".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    erase(f, 3).await.unwrap();
    let request = read_person_request(
        &f.state,
        &f.person,
        SPACE,
        &pending.person_request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(request.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(request.details.cause.as_deref(), Some("knowledge_erased"));
    assert_eq!(
        request.details.proposals[0].status,
        PersonRequestStatus::Withdrawn
    );
}

#[tokio::test]
async fn erasing_the_attaching_version_keeps_the_file_on_the_entry() {
    with_sqlite(async |f, _| keeps_attached_file(f).await).await;
    with_postgres(keeps_attached_file).await;
}

async fn keeps_attached_file(f: &Fixture) {
    f.space().await;
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    let attached = attach(f, f.person.clone(), (&entry.id, 1)).await;
    erase(f, 2).await.unwrap();
    let current = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(current.version, Some(1));
    assert_eq!(current.files.len(), 1);
    assert_eq!(
        current.files[0].id.to_string(),
        attached.file.as_ref().unwrap().id
    );
    let next = change(&f.state, &f.person, Some("Next"), None, 1)
        .await
        .unwrap();
    assert_eq!(next.files.len(), 1);
}

#[tokio::test]
async fn restore_proposal_lists_file_kept_after_attaching_version_is_erased() {
    with_sqlite(async |f, _| lists_kept_file(f).await).await;
    with_postgres(lists_kept_file).await;
}

async fn lists_kept_file(f: &Fixture) {
    f.space().await;
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    attach(f, f.person.clone(), (&entry.id, 1)).await;
    f.state
        .run_write(async |w| {
            let at = VersionedKnowledgeTarget::new(target().unwrap(), 2).unwrap();
            delete_knowledge_entry(w, &f.person, SPACE, at).await
        })
        .await
        .unwrap();
    erase(f, 2).await.unwrap();
    let editor = person(f, "editor").await.unwrap();
    member(f, "editor", SpaceRole::Contributor).await.unwrap();
    f.state
        .run_write(async |w| {
            let at = VersionedKnowledgeTarget::new(target().unwrap(), 3).unwrap();
            roll_back_knowledge_entry(w, &editor, SPACE, at, 1).await
        })
        .await
        .unwrap();
    let filters = KnowledgeProposalFilters::default();
    let waiting = list_knowledge_proposals(&f.state, &f.person, SPACE, page(), filters)
        .await
        .unwrap();
    let after = waiting.page.items[0].proposals[0]
        .change
        .entry
        .as_ref()
        .unwrap();
    assert_eq!(after.files[0].name, "evidence.txt");
}

async fn seed(f: &Fixture) {
    f.space().await;
    create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    change(
        &f.state,
        &f.person,
        Some("Second"),
        Some("Second summary"),
        1,
    )
    .await
    .unwrap();
    change(&f.state, &f.person, Some("Third"), Some("Third summary"), 2)
        .await
        .unwrap();
}

async fn erase(f: &Fixture, version: i64) -> Result<EraseKnowledgeResult, KnowledgeError> {
    f.state
        .run_write(async |w| {
            confirm_erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target().unwrap()),
                    proposal: None,
                    version: Some(version),
                    confirm: RemovalConfirmation::Preview,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await
}

async fn set_rule(f: &Fixture, caller: &Caller, key: &str, version: i64, rule: bool) {
    f.state
        .run_write(async |w| {
            rule_knowledge(
                w,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::from_reference(key.into()).unwrap(),
                    version,
                )
                .unwrap(),
                rule,
            )
            .await
        })
        .await
        .unwrap();
}

async fn approve_rule_erasure(f: &Fixture, version: i64) {
    let input: AskControlOperation = serde_json::from_value(serde_json::json!({
        "operation":"erase_knowledge",
        "arguments":{"entry":"K-1","name":"Guide","version":version}
    }))
    .unwrap();
    let asked = f
        .state
        .run_write(async |w| ask_control_operation(w, &f.agent, Some(SPACE), input).await)
        .await
        .unwrap();
    let person = browser(&f.person);
    let outcome = approve(&f.state, &person, &asked.request.details.id)
        .await
        .unwrap();
    let ApproveRequestOutcome::Done(decided) = outcome else {
        panic!("expected approved erasure");
    };
    for request in [
        decided.request,
        read_person_request(&f.state, &f.agent, SPACE, &asked.request.details.id)
            .await
            .unwrap(),
    ] {
        let Some(RequestWords::Approval(words)) = request.details.words else {
            panic!("expected approval words");
        };
        assert!(
            words
                .values
                .iter()
                .any(|value| value.value.contains("plain entry")),
            "{:?}",
            words.values
        );
    }
}

#[tokio::test]
async fn erase_version_erases_approved_proposal_text() {
    with_sqlite(async |f, _| erases_approved_proposal(f).await).await;
    with_postgres(erases_approved_proposal).await;
}

async fn erases_approved_proposal(f: &Fixture) {
    f.space().await;
    let draft = submit_and_approve(f, create_guide_proposal(), 0).await;
    let update =
        submit_and_approve_revised(f, change_guide_proposal("Secret summary", "Secret body", 1))
            .await;
    change(&f.state, &f.person, Some("Keep v3"), None, 2)
        .await
        .unwrap();
    let child_id = &update.person_request.details.proposals[0].id;
    add_test_comment(
        f,
        CommentTarget {
            space: SPACE,
            record: CommentRecordRef::Proposal(child_id),
        },
    )
    .await;
    let preview = preview_version_erasure(f, 2).await;
    assert_eq!((preview.proposals, preview.comments), (1, 1));
    erase(f, 2).await.unwrap();
    assert_proposal_erased_after_version(f, &update.person_request.details.id, child_id).await;
    erase(f, 1).await.unwrap();
    assert_proposal_erased_after_version(
        f,
        &draft.0.person_request.details.id,
        &draft.0.person_request.details.proposals[0].id,
    )
    .await;
    let current = read_knowledge_entry(&f.state, &f.person, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(
        (current.version, current.content.as_deref()),
        (Some(3), Some("Keep v3"))
    );
}

#[tokio::test]
async fn erase_version_handles_pre_erased_and_batch_proposals() {
    with_sqlite(async |f, _| erases_batch_and_pre_erased(f).await).await;
    with_postgres(erases_batch_and_pre_erased).await;
}

async fn erases_batch_and_pre_erased(f: &Fixture) {
    f.space().await;
    create(&f.state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    create(&f.state, &f.person, "Sibling", "Keep", "Sibling body")
        .await
        .unwrap();
    let batch = submit_and_approve_batch(f).await;
    let pre = submit_and_approve(f, change_guide_proposal("Pre summary", "Third", 2), 0).await;
    let pre_id = &pre.0.person_request.details.proposals[0].id;
    super::erase_proposal::erase_text(&f.state, &f.person, (pre_id, "Guide"))
        .await
        .unwrap();
    assert_eq!(preview_version_erasure(f, 3).await.proposals, 0);
    erase(f, 3).await.unwrap();
    erase(f, 2).await.unwrap();
    let after = read_person_request(&f.state, &f.person, SPACE, &batch.person_request.details.id)
        .await
        .unwrap();
    assert!(after.details.proposals[0].erased.is_some());
    assert!(after.details.proposals[1].erased.is_none());
    assert_eq!(
        after.details.proposals[1].new_content.as_deref(),
        Some("Keep sibling")
    );
}

fn create_guide_proposal() -> PersonRequestContent {
    PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(
            "Guide".into(),
            None,
            "Initial summary".into(),
            "Initial body".into(),
        )
        .unwrap(),
        rationale: Some("Initial rationale".into()),
    }
}

fn change_guide_proposal(summary: &str, body: &str, base: i64) -> PersonRequestContent {
    PersonRequestContent::Change {
        target: VersionedKnowledgeTarget::new(target().unwrap(), base).unwrap(),
        changes: KnowledgeChanges::new(
            None,
            DisplayNameChange::Keep,
            Some(summary.into()),
            Some(body.into()),
            None,
        )
        .unwrap(),
        rationale: Some("Secret rationale".into()),
    }
}

async fn preview_version_erasure(f: &Fixture, version: i64) -> lorebay_core::EraseKnowledgePreview {
    let Err(KnowledgeError::EraseConfirm(preview)) = f
        .state
        .run_write(async |w| {
            erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target().unwrap()),
                    proposal: None,
                    version: Some(version),
                    confirm: RemovalConfirmation::Preview,
                    name: None,
                },
            )
            .await
        })
        .await
    else {
        panic!("expected preview");
    };
    preview
}

async fn submit_and_approve_batch(f: &Fixture) -> lorebay_core::SubmittedPersonRequest {
    let batch = f
        .state
        .run_write(async |w| {
            submit_person_requests(
                w,
                &f.agent,
                PersonRequestSource::Space(SPACE),
                vec![
                    change_guide_proposal("Batch secret", "Batch body", 1),
                    PersonRequestContent::Change {
                        target: VersionedKnowledgeTarget::new(
                            KnowledgeTarget::from_reference("K-2".into()).unwrap(),
                            1,
                        )
                        .unwrap(),
                        changes: KnowledgeChanges::new(
                            None,
                            DisplayNameChange::Keep,
                            None,
                            Some("Keep sibling".into()),
                            None,
                        )
                        .unwrap(),
                        rationale: Some("Update sibling".into()),
                    },
                ],
            )
            .await
        })
        .await
        .unwrap()
        .pop()
        .unwrap();
    for index in [0, 1] {
        let proposal = &batch.person_request.details.proposals[index];
        f.state
            .run_write(async |w| {
                approve_person_request(
                    w,
                    &browser(&f.person),
                    SPACE,
                    &batch.proposal_ids[index],
                    (proposal.hash.clone(), None),
                )
                .await
            })
            .await
            .unwrap();
    }
    batch
}

async fn submit_and_approve(
    f: &Fixture,
    content: PersonRequestContent,
    index: usize,
) -> (lorebay_core::SubmittedPersonRequest, ()) {
    let pending = f
        .state
        .run_write(async |w| {
            submit_person_request(w, &f.agent, PersonRequestSource::Space(SPACE), content).await
        })
        .await
        .unwrap();
    let proposal = &pending.person_request.details.proposals[index];
    f.state
        .run_write(async |w| {
            approve_person_request(
                w,
                &browser(&f.person),
                SPACE,
                &pending.proposal_ids[index],
                (proposal.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
    (pending, ())
}

async fn submit_and_approve_revised(
    f: &Fixture,
    content: PersonRequestContent,
) -> lorebay_core::SubmittedPersonRequest {
    let pending = f
        .state
        .run_write(async |w| {
            submit_person_request(w, &f.agent, PersonRequestSource::Space(SPACE), content).await
        })
        .await
        .unwrap();
    let request_id = &pending.person_request.details.id;
    let proposal_id = &pending.proposal_ids[0];
    f.state
        .run_write(async |w| {
            revise_person_request(
                w,
                &f.agent,
                SPACE,
                request_id,
                PersonRequestRevision {
                    goal: None,
                    proposal_id: proposal_id.clone(),
                    changes: None,
                    rationale: Some("Revised secret rationale".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let (revised, _) =
        lorebay_core::read_person_request_by_proposal_id(&f.state, &f.person, proposal_id)
            .await
            .unwrap();
    let hash = revised.details.proposals[0].hash.clone();
    f.state
        .run_write(async |w| {
            approve_person_request(w, &browser(&f.person), SPACE, proposal_id, (hash, None)).await
        })
        .await
        .unwrap();
    pending
}

async fn assert_proposal_erased_after_version(f: &Fixture, request_id: &str, proposal_id: &str) {
    let request = read_person_request(&f.state, &f.person, SPACE, request_id)
        .await
        .unwrap();
    assert_eq!(request.details.status, PersonRequestStatus::Resolved);
    let child = request
        .details
        .proposals
        .iter()
        .find(|p| p.id == proposal_id)
        .unwrap();
    assert_eq!(child.status, PersonRequestStatus::Approved);
    assert!(child.erased.is_some());
    assert!(
        child.new_content.is_none() && child.new_summary.is_none() && child.rationale.is_none()
    );
    let Some(RequestWords::Proposal(words)) = &request.details.words else {
        panic!("expected proposal words");
    };
    let word_item = words
        .proposals
        .iter()
        .find(|p| p.id == proposal_id)
        .unwrap();
    assert!(word_item.difference.is_empty());
    let revisions = list_request_revisions(
        &f.state,
        &f.person,
        ProposalRevisionsTarget {
            space: SPACE,
            request: request_id,
            proposal_id: Some(proposal_id),
        },
        page(),
    )
    .await
    .unwrap();
    assert!(revisions.items.is_empty());
    assert!(
        list_comments(
            &f.state,
            &f.person,
            CommentTarget {
                space: SPACE,
                record: CommentRecordRef::Proposal(proposal_id),
            },
            page()
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn erase_taken_back_version_withdraws_reopened_request_and_tells_agent() {
    with_sqlite(async |f, _| erases_taken_back_version(f).await).await;
    with_postgres(erases_taken_back_version).await;
}

async fn erases_taken_back_version(f: &Fixture) {
    f.space().await;
    let (state, relay_agent) = relay_state(f, Default::default());
    let proposer = f.agent_named(&f.person, "Proposer").await;
    let request_id = submit_approve_and_take_back(&state, f, (&proposer, &relay_agent)).await;
    assert_reopened_erase_preview(&state, f).await;
    list_arrivals(&state, &proposer, None).await.unwrap();
    state
        .run_write(async |w| {
            confirm_erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target().unwrap()),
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
    assert_reopened_erased(&state, f, &proposer, &request_id).await;
}

async fn submit_approve_and_take_back(
    state: &LibraryState,
    f: &Fixture,
    (proposer, relay_agent): (&Caller, &Caller),
) -> String {
    create(state, &f.person, "Guide", "Summary", "Original")
        .await
        .unwrap();
    let pending = state
        .run_write(async |w| {
            submit_person_request(
                w,
                proposer,
                PersonRequestSource::Space(SPACE),
                change_guide_proposal("Secret summary", "Secret body", 1),
            )
            .await
        })
        .await
        .unwrap();
    let request_id = pending.person_request.details.id.clone();
    let proposal_id = pending.proposal_ids[0].clone();
    let hash = pending.person_request.details.proposals[0].hash.clone();
    state
        .run_write(async |w| {
            approve_person_request(
                w,
                relay_agent,
                SPACE,
                &proposal_id,
                (hash, Some("Please approve this change.".into())),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |w| {
            not_me_knowledge(
                w,
                &f.person,
                SPACE,
                target().unwrap(),
                NotMeKnowledgeInput {
                    version: Some(2),
                    mark: None,
                    confirm: true,
                    quote: None,
                    preview: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    request_id
}

async fn assert_reopened_erase_preview(state: &LibraryState, f: &Fixture) {
    let Err(KnowledgeError::EraseConfirm(preview)) = state
        .run_write(async |w| {
            erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target().unwrap()),
                    proposal: None,
                    version: Some(2),
                    confirm: RemovalConfirmation::Preview,
                    name: None,
                },
            )
            .await
        })
        .await
    else {
        panic!("expected preview");
    };
    assert_eq!(preview.proposals, 1);
    assert!(
        preview
            .words()
            .iter()
            .any(|line| line.english().contains("open request closes")),
        "{:?}",
        preview
            .words()
            .iter()
            .map(|line| line.english())
            .collect::<Vec<_>>()
    );
}

async fn assert_reopened_erased(
    state: &LibraryState,
    f: &Fixture,
    proposer: &Caller,
    request_id: &str,
) {
    let request = read_person_request(state, &f.person, SPACE, request_id)
        .await
        .unwrap();
    assert_eq!(request.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(request.details.cause.as_deref(), Some("knowledge_erased"));
    let child = &request.details.proposals[0];
    assert_eq!(child.status, PersonRequestStatus::Withdrawn);
    assert!(child.erased.is_some());
    assert!(
        child.new_content.is_none() && child.new_summary.is_none() && child.rationale.is_none()
    );
    let events = wait_for_events(&f.database, 1, |event| {
        event.kind == REQUEST_WITHDRAWN.name
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id.to_string() == request_id)
    })
    .await
    .unwrap();
    assert!(
        events
            .iter()
            .any(|event| event.kind == REQUEST_WITHDRAWN.name
                && event.metadata["cause"] == "knowledge_erased"),
        "{events:?}"
    );
    let arrivals = deliver_ordinary_arrivals(state, proposer).await.unwrap();
    assert!(
        arrivals
            .items
            .iter()
            .any(|item| item.kind == "withdrawal"
                && item.request_id.as_deref() == Some(request_id)),
        "{arrivals:?}"
    );
}
