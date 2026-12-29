use lorebay_core::{
    ApproveRequestOutcome, AskControlOperation, Caller, DisplayNameChange, EraseKnowledgeInput,
    EraseKnowledgeResult, KnowledgeChanges, KnowledgeError, KnowledgeInputError, KnowledgeTarget,
    PersonRequestContent, PersonRequestSource, PersonRequestStatus, RequestApproval, RequestWords,
    VersionedKnowledgeTarget, approve_person_request, approve_request_in_namespace,
    ask_control_operation, delete_knowledge_entry, erase_knowledge, knowledge_version_kept,
    list_knowledge_rules, list_knowledge_versions, read_knowledge_entry, read_knowledge_version,
    read_person_request, roll_back_knowledge_entry, rule_knowledge, submit_person_request,
};

use super::{change, create, target};
use crate::helpers::{Fixture, SPACE, add_test_comment, browser, page, with_postgres, with_sqlite};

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
                    confirm: false,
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
            erase_knowledge(
                w,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    target: Some(target().unwrap()),
                    proposal: None,
                    version: Some(version),
                    confirm: true,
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
    let outcome = f
        .state
        .run_write(async |w| {
            approve_request_in_namespace(
                w,
                &browser(&f.person),
                &asked.request.details.id,
                RequestApproval::default(),
            )
            .await
        })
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
