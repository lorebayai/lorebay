use std::collections::HashMap;
use std::slice::from_ref;

use anyhow::Context;
use lorebay_core::{
    AllowAll, Caller, Comment, CommentCall, CommentCallIds, CommentError, CommentNotificationRead,
    CommentRecordRef, CommentReplay, CommentState, CommentTarget, DisplayNameChange,
    KnowledgeChanges, KnowledgeEntry, KnowledgeError, KnowledgeFilters, KnowledgeInputError,
    KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, NewComment, NewKnowledgeEntry,
    NotificationObjectKind, NotificationReadCandidate, PersonRequestContent, PersonRequestSource,
    VersionedKnowledgeTarget, WriteOperation, add_comment, change_knowledge_entry,
    comment_purge_functions, create_knowledge_entry, delete_knowledge_entry, list_comments,
    list_knowledge, move_knowledge_entry, prepare_comment_call, read_comment_notifications_in,
    read_knowledge_entry, replay_comment, roll_back_knowledge_entry, submit_person_requests,
};
use lorebay_database::begin_read;
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeRequest, Scope, ScopeKind,
    erase,
};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Pause, Records, SPACE, add_test_comment, assert_record_refs, next_pid, page,
    test_comment_count, wait_for_events, with_postgres, with_sqlite,
};
use super::person_requests::writes::{member, person};

mod rules_limit;
mod search;

#[tokio::test]
async fn erased_proposal_refuses_new_and_replayed_comments_but_keeps_its_sibling() {
    with_sqlite(async |fixture, _| assert_proposal_erasure(fixture).await).await;
    with_postgres(assert_proposal_erasure).await;
}

#[tokio::test]
async fn erased_knowledge_version_keeps_the_thread_with_replies_on_other_versions() {
    with_sqlite(async |fixture, _| assert_version_erasure(fixture).await).await;
    with_postgres(assert_version_erasure).await;
}

async fn assert_proposal_erasure(fixture: &Fixture) {
    fixture.space().await;
    let ids = submit_comment_proposals(fixture).await;
    let [first, sibling] = ids.as_slice() else {
        panic!("Expected two proposals in the request")
    };
    let first = comment_target(CommentRecordRef::Proposal(first));
    let sibling = comment_target(CommentRecordRef::Proposal(sibling));
    let stored = add_test_comment(fixture, first).await;
    let kept = add_test_comment(fixture, sibling).await;
    let expected = prepare_add(fixture, first).await;
    let scope = Scope {
        kind: ScopeKind::Record,
        id: expected.record_id,
    };
    erase_comment_scope(fixture, &scope, expected.space_id, ErasureCause::Erasure).await;
    assert_erased_proposal(fixture, first, expected, stored.id).await;
    let sibling_page = list_comments(&fixture.state, &fixture.person, sibling, page())
        .await
        .unwrap();
    assert_eq!(sibling_page.count, 1);
    assert_eq!(sibling_page.items[0].id, kept.id);
}

async fn submit_comment_proposals(fixture: &Fixture) -> Vec<String> {
    let mut submissions = fixture
        .state
        .run_write(async |write| {
            let contents = ["Release guide", "Review guide"]
                .into_iter()
                .map(|path| PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        path.to_owned(),
                        None,
                        "Draft guide".to_owned(),
                        "Review the steps.".to_owned(),
                    )
                    .unwrap(),
                    rationale: Some("Fill a gap in the handoff.".to_owned()),
                })
                .collect();
            submit_person_requests(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                contents,
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(submissions.len(), 1);
    submissions.pop().unwrap().proposal_ids
}

async fn assert_erased_proposal(
    fixture: &Fixture,
    first: CommentTarget<'_>,
    expected: CommentCallIds,
    comment_id: Uuid,
) {
    assert!(matches!(
        list_comments(&fixture.state, &fixture.person, first, page()).await,
        Err(CommentError::NotFound)
    ));
    assert!(matches!(
        fixture
            .state
            .run_write(async |write| {
                add_comment(
                    write,
                    &fixture.person,
                    first,
                    NewComment::builder().body("A second review").build(),
                    &expected,
                )
                .await
            })
            .await,
        Err(CommentError::NotFound)
    ));
    assert!(matches!(
        replay_comment(
            &fixture.state,
            &fixture.person,
            CommentReplay {
                target: first,
                operation: WriteOperation::AddComment,
                comment_id,
            }
        )
        .await,
        Err(CommentError::NotFound)
    ));
}

async fn assert_version_erasure(fixture: &Fixture) {
    fixture.space().await;
    let entry = create(
        &fixture.state,
        &fixture.person,
        "Handoff",
        "Release handoff",
        "Review the draft.",
    )
    .await
    .unwrap();
    let target = comment_target(CommentRecordRef::Entry(&entry.key));
    let first = add_entry_comment(fixture, target, None, 1).await;
    assert_eq!(first.mentions.len(), 1);
    change(
        &fixture.state,
        &fixture.person,
        Some("Review the final checklist."),
        None,
        1,
    )
    .await
    .unwrap();
    let old_reply = add_entry_comment(fixture, target, Some(first.number), 1).await;
    let surviving_reply = add_entry_comment(fixture, target, Some(first.number), 2).await;
    assert_eq!(test_comment_count(fixture, target).await, 3);
    let candidates = mention_candidates(fixture).await;
    assert_eq!(candidates.len(), 3);
    let scope = Scope {
        kind: ScopeKind::Version,
        id: first.version.unwrap().id.unwrap(),
    };
    erase_comment_scope(
        fixture,
        &scope,
        prepare_add(fixture, target).await.space_id,
        ErasureCause::Deletion,
    )
    .await;
    assert_erased_thread(fixture, target, &first, &surviving_reply).await;
    assert_reply_quote(fixture, &candidates, surviving_reply.id).await;
    let first_sweep = purge_comments(fixture, &scope, ErasureCause::Deletion, 1).await;
    assert!(
        first_sweep
            .iter()
            .any(|key| key.ends_with(&old_reply.id.to_string()))
    );
    assert_erased_thread(fixture, target, &first, &surviving_reply).await;
    let second_sweep = purge_comments(fixture, &scope, ErasureCause::Deletion, 1).await;
    assert_eq!(second_sweep, vec![format!("comment:{}", first.id)]);
    assert_erased_thread(fixture, target, &first, &surviving_reply).await;
    assert_reply_quote(fixture, &candidates, surviving_reply.id).await;
    assert_eq!(add_test_comment(fixture, target).await.number, 4);
    assert_removed_and_erased_entry(fixture, &entry, &candidates, surviving_reply.id).await;
}

fn comment_target(record: CommentRecordRef<'_>) -> CommentTarget<'_> {
    CommentTarget {
        space: SPACE,
        record,
    }
}

async fn assert_removed_and_erased_entry(
    fixture: &Fixture,
    entry: &KnowledgeEntry,
    candidates: &[NotificationReadCandidate],
    reply: Uuid,
) {
    fixture
        .state
        .run_write(async |write| {
            delete_knowledge_entry(
                write,
                &fixture.person,
                SPACE,
                VersionedKnowledgeTarget::new(
                    KnowledgeTarget::from_reference(entry.key.clone()).unwrap(),
                    2,
                )
                .unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let candidate = candidates
        .iter()
        .find(|candidate| candidate.id == reply)
        .unwrap();
    let read = read_mentions(fixture, from_ref(candidate))
        .await
        .remove(&reply)
        .unwrap();
    let removal = read.removal.unwrap();
    assert!(removal.at.is_some());
    let removed = format!("Removed by {} · ", removal.by.unwrap());
    let title = read.records[0].title.as_deref().unwrap();
    assert!(title.starts_with(&removed), "{title}");
    assert!(read.quote.is_some(), "Removal keeps the live comment");
    let scope = Scope {
        kind: ScopeKind::Record,
        id: candidate.refs[1].1,
    };
    erase_comment_scope(
        fixture,
        &scope,
        candidate.space_id.unwrap(),
        ErasureCause::Erasure,
    )
    .await;
    assert_erased_mention(fixture, candidate).await;
    purge_comments(fixture, &scope, ErasureCause::Erasure, 99).await;
    assert_erased_mention(fixture, candidate).await;
}

async fn assert_erased_mention(fixture: &Fixture, candidate: &NotificationReadCandidate) {
    let read = &read_mentions(fixture, from_ref(candidate)).await[&candidate.id];
    assert!(read.erased && read.quote.is_none() && read.link.is_none());
    assert_eq!(read.records[0].state.as_deref(), Some("Erased"));
    assert!(
        read.records[0].id.is_none(),
        "An erased record leaves only its key and tombstone"
    );
}

async fn mention_candidates(fixture: &Fixture) -> Vec<NotificationReadCandidate> {
    let events = wait_for_events(&fixture.database, 3, |event| event.kind == "comment.added")
        .await
        .unwrap();
    events
        .into_iter()
        .filter(|event| event.kind == "comment.added")
        .map(|event| {
            let record = event.refs.record.unwrap();
            let outer = event.refs.outermost.unwrap();
            NotificationReadCandidate::builder()
                .id(record.id)
                .agent_id(None)
                .event_id(Some(event.id))
                .kind(NotificationObjectKind::Notice)
                .refs(vec![(record.kind, record.id), (outer.kind, outer.id)])
                .space_id(event.refs.space_id)
                .type_key("comments.mentioned")
                .build()
        })
        .collect()
}

async fn assert_reply_quote(
    fixture: &Fixture,
    candidates: &[NotificationReadCandidate],
    reply: Uuid,
) {
    let result = read_mentions(fixture, candidates).await;
    assert_eq!(
        result.len(),
        1,
        "Tombstones hide a deleted version before and after purge"
    );
    assert!(
        result[&reply]
            .quote
            .as_ref()
            .is_some_and(|quote| quote == "Follow up on version 2, @alice.")
    );
}

async fn read_mentions(
    fixture: &Fixture,
    candidates: &[NotificationReadCandidate],
) -> HashMap<Uuid, CommentNotificationRead> {
    let tx = begin_read(&fixture.database).await.unwrap();
    read_comment_notifications_in(
        &tx,
        &fixture.person,
        &AllowAll,
        (&"https://lorebay.example.com/".parse().unwrap(), true),
        candidates,
    )
    .await
    .unwrap()
}

async fn prepare_add(fixture: &Fixture, target: CommentTarget<'_>) -> CommentCallIds {
    prepare_comment_call(
        &fixture.state,
        &fixture.person,
        CommentCall {
            target,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap()
}

async fn add_entry_comment(
    fixture: &Fixture,
    target: CommentTarget<'_>,
    first: Option<i64>,
    version: i64,
) -> Comment {
    let expected = prepare_add(fixture, target).await;
    fixture
        .state
        .run_write(async |write| {
            add_comment(
                write,
                &fixture.person,
                target,
                NewComment {
                    body: format!("Follow up on version {version}, @alice."),
                    reply_to: first,
                    version: Some(version),
                },
                &expected,
            )
            .await
        })
        .await
        .unwrap()
        .comment
}

async fn erase_comment_scope(
    fixture: &Fixture,
    scope: &Scope,
    space_id: Uuid,
    cause: ErasureCause,
) {
    let erasure = Erasure {
        scope: *scope,
        tenant_id: Some(fixture.person.tenant_id.parse().unwrap()),
        space_id: Some(space_id),
        cause,
        class: PurgeClass::Hour,
    };
    fixture
        .runtime
        .write(async |tx| erase(tx, &fixture.registry, &[erasure], &ErasureParts::new()).await)
        .await
        .unwrap();
}

async fn assert_erased_thread(
    fixture: &Fixture,
    target: CommentTarget<'_>,
    first: &Comment,
    reply: &Comment,
) {
    let thread = list_comments(&fixture.state, &fixture.person, target, page())
        .await
        .unwrap();
    assert_eq!(
        thread.count, 2,
        "the surviving reply needs its thread header"
    );
    let [header, visible] = thread.items.as_slice() else {
        panic!("Expected a header and one reply")
    };
    assert_eq!(
        (header.id, header.state, &header.body),
        (first.id, CommentState::Deleted, &None)
    );
    assert!(header.version.is_none());
    assert!(header.mentions.is_empty());
    assert_eq!((visible.id, visible.thread), (reply.id, Some(first.number)));
    assert_eq!(visible.version.unwrap().number, 2);
}

async fn purge_comments(
    fixture: &Fixture,
    scope: &Scope,
    cause: ErasureCause,
    limit: u64,
) -> Vec<String> {
    let function = comment_purge_functions()
        .into_iter()
        .find(|f| f.scope_kind() == scope.kind && f.cause() == cause)
        .unwrap();
    let mut keys = Vec::new();
    let mut after = None;
    loop {
        let ranges = fixture
            .runtime
            .write(async |tx| function.split(tx, scope, after.as_deref(), limit).await)
            .await
            .unwrap();
        let range = match ranges.into_iter().next() {
            Some(range) => range,
            None if after.is_none() => KeyRange {
                from: None,
                to: None,
            },
            None => break,
        };
        let request = PurgeRequest {
            step_rows: 250,
            scope,
            from: range.from.as_deref(),
            to: range.to.as_deref(),
            class: PurgeClass::Hour,
            part: None,
        };
        let step = fixture
            .runtime
            .write(async |tx| function.purge(tx, &request).await)
            .await
            .unwrap();
        assert!(step.done);
        keys.extend(step.last_key);
        after = range.to;
        if after.is_none() {
            break;
        }
    }
    keys
}

#[tokio::test]
async fn rule_knowledge_keeps_combined_limit_when_marks_race() {
    with_postgres(async |fixture| {
        fixture.space().await;
        for path in ["First", "Second"] {
            create(
                &fixture.state,
                &fixture.person,
                path,
                "Rule",
                &"界".repeat(6000),
            )
            .await
            .unwrap();
        }
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let marking = tokio::spawn(async move { mark_rule(&first, &person, "K-1").await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let concurrent = tokio::spawn(async move { mark_rule(&second, &person, "K-2").await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(marking.await.unwrap().unwrap().rules_after.share, 60);
        assert_eq!(
            concurrent.await.unwrap().unwrap_err().code(),
            "knowledge.rules_limit_reached"
        );
        for (key, rule) in [("K-1", true), ("K-2", false)] {
            let entry = read_knowledge_entry(
                &fixture.state,
                &fixture.person,
                SPACE,
                KnowledgeTarget::from_reference(key.to_owned()).unwrap(),
            )
            .await
            .unwrap();
            assert_eq!(entry.rule, rule);
        }
        assert_rule_change_record(fixture, &records).await.unwrap();
    })
    .await;
}

async fn assert_rule_change_record(fixture: &Fixture, records: &Records) -> anyhow::Result<()> {
    let rule_change = |event: &lorebay_core::Event| event.kind == "knowledge.rule_changed";
    let events = wait_for_events(&fixture.database, 1, rule_change).await?;
    let version = events
        .iter()
        .find(|event| rule_change(event))
        .and_then(|event| event.metadata["version_id"].as_str())
        .context("rule change version ID")?
        .parse::<Uuid>()?;
    let records = records.lock().map_err(|error| anyhow::anyhow!("{error}"))?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].len(), 1);
    let record = &records[0][0];
    assert_eq!(record.operation, WriteOperation::RuleKnowledge);
    assert_eq!(
        serde_json::json!(record.metadata),
        serde_json::json!({"before":{"rule":false},"after":{"rule":true},"version_id":version})
    );
    Ok(())
}

async fn mark_rule(
    state: &LibraryState,
    caller: &Caller,
    key: &str,
) -> Result<lorebay_core::KnowledgeRuleChange, KnowledgeError> {
    let KnowledgeWriteOutcome::Direct(change) = state
        .run_write(async |write| {
            lorebay_core::rule_knowledge(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(key.to_owned())?, 1)?,
                true,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct rule change").into());
    };
    Ok(change)
}

#[tokio::test]
async fn create_knowledge_entry_keeps_one_entry_when_one_name_is_created_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let creation =
            tokio::spawn(async move { create(&first, &person, "Guide", "First", "Content").await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let duplicate =
            tokio::spawn(
                async move { create(&second, &person, "guide", "Second", "Content").await },
            );
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(creation.await.unwrap().unwrap().key, "K-1");
        assert_eq!(
            duplicate.await.unwrap().unwrap_err().code(),
            "knowledge.name_taken"
        );
        let listed = list_knowledge(
            &fixture.state,
            &fixture.person,
            SPACE,
            page(),
            KnowledgeFilters::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].summary.as_deref(), Some("First"));
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::CreateKnowledgeEntry
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
    })
    .await;
}

#[tokio::test]
async fn stale_knowledge_edit_offers_merge_for_separate_lines() {
    with_sqlite(async |fixture, _| {
        assert_stale_knowledge_edit(fixture, "A\n\nMine", Some("Latest\n\nMine")).await;
    })
    .await;
    with_postgres(async |fixture| {
        assert_stale_knowledge_edit(fixture, "A\n\nMine", Some("Latest\n\nMine")).await;
    })
    .await;
}

#[tokio::test]
async fn stale_knowledge_edit_refuses_overlap_without_writing() {
    with_sqlite(async |fixture, _| {
        assert_stale_knowledge_edit(fixture, "Mine\n\nC", None).await;
    })
    .await;
    with_postgres(async |fixture| assert_stale_knowledge_edit(fixture, "Mine\n\nC", None).await)
        .await;
}

#[tokio::test]
async fn stale_contributor_proposal_refuses_merge_when_text_would_be_removed() {
    with_sqlite(async |fixture, _| assert_stale_contributor_proposal(fixture).await).await;
    with_postgres(assert_stale_contributor_proposal).await;
}

async fn assert_stale_contributor_proposal(fixture: &Fixture) {
    fixture.space().await;
    let contributor = person(fixture, "editor").await.unwrap();
    member(fixture, "editor", lorebay_core::SpaceRole::Contributor)
        .await
        .unwrap();
    create(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Initial",
        "A\n\nC",
    )
    .await
    .unwrap();
    change(
        &fixture.state,
        &fixture.person,
        Some("Latest\n\nC"),
        None,
        1,
    )
    .await
    .unwrap();

    let draft = "A\n\nUse `<!--` to open a comment.\n\nSave the file.";
    let error = change(&fixture.state, &contributor, Some(draft), None, 1)
        .await
        .unwrap_err();
    assert!(
        matches!(error, KnowledgeError::VersionChanged { current_version: 2 }),
        "Unexpected refusal: {error:?}"
    );
}

async fn assert_stale_knowledge_edit(fixture: &Fixture, draft: &str, merged: Option<&str>) {
    fixture.space().await;
    let (state, caller) = (&fixture.state, &fixture.person);
    create(state, caller, "Guide", "Initial", "A\n\nC")
        .await
        .unwrap();
    change(state, caller, Some("Latest\n\nC"), None, 1)
        .await
        .unwrap();
    let error = change(state, caller, Some(draft), None, 1)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "knowledge.version_changed");
    match error {
        KnowledgeError::MergeAvailable(2, text) => {
            assert_eq!(Some(text.as_str()), merged);
        }
        KnowledgeError::VersionChanged { current_version: 2 } => assert_eq!(merged, None),
        other => panic!("Unexpected refusal: {other}"),
    }
    let current = read_knowledge_entry(state, caller, SPACE, target().unwrap())
        .await
        .unwrap();
    assert_eq!(current.version, Some(2));
    assert_eq!(current.content.as_deref(), Some("Latest\n\nC"));
}

#[tokio::test]
async fn change_knowledge_entry_numbers_versions_consecutively_when_changed_concurrently() {
    with_postgres(async |fixture| {
        fixture.space().await;
        create(&fixture.state, &fixture.person, "Guide", "Initial", "Keep")
            .await
            .unwrap();
        let held = Pause::default();
        let records = Records::default();
        let first = fixture.state_with(Gates {
            before_commit: Some(held.gate()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let changing =
            tokio::spawn(async move { change(&first, &person, None, Some("First"), 1).await });
        held.reached().await;
        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        let person = fixture.person.clone();
        let concurrent =
            tokio::spawn(async move { change(&second, &person, Some("Latest"), None, 2).await });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();
        assert_eq!(changing.await.unwrap().unwrap().version, Some(2));
        let changed = concurrent.await.unwrap().unwrap();
        assert_eq!(changed.version, Some(3));
        assert_eq!(changed.summary.as_deref(), Some("First"));
        assert_eq!(changed.content.as_deref(), Some("Latest"));
        let read = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target().unwrap())
            .await
            .unwrap();
        let mut read_json = serde_json::to_value(read).unwrap();
        if let Some(obj) = read_json.as_object_mut() {
            obj.remove("flags");
            obj.remove("review_date");
            obj.remove("can_mark");
            obj.remove("linked_from");
        }
        assert_eq!(read_json, serde_json::to_value(changed).unwrap());
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::ChangeKnowledgeEntry
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
    })
    .await;
}

#[tokio::test]
async fn list_knowledge_matches_keyword_when_case_or_accent_differs() {
    let invalid = KnowledgeFilters::new(None, Some("Bad\0keyword".to_owned()));
    assert!(matches!(invalid, Err(KnowledgeError::InvalidFilter)));
    with_postgres(assert_case_and_accent_keywords).await;
    with_sqlite(async |fixture, _| assert_case_and_accent_keywords(fixture).await).await;
}

#[tokio::test]
async fn list_knowledge_matches_keyword_in_any_script() {
    with_postgres(assert_script_keywords).await;
    with_sqlite(async |fixture, _| assert_script_keywords(fixture).await).await;
}

async fn assert_case_and_accent_keywords(fixture: &Fixture) {
    fixture.space().await;
    for (name, summary, content) in [
        ("BUILD A%_B\\ \u{00C4}", "First", "Body"),
        ("Other", "BUILD AxxB/ \u{00E4}", "Body"),
        ("Third", "Notes", "BUILD content"),
    ] {
        create(&fixture.state, &fixture.person, name, summary, content)
            .await
            .unwrap();
    }
    for (keyword, expected) in [
        ("build", vec!["K-1", "K-2", "K-3"]),
        ("a%_b\\", vec!["K-1"]),
        ("%", vec!["K-1"]),
        ("_", vec!["K-1"]),
        ("\\", vec!["K-1"]),
        ("\u{00C4}", vec!["K-1", "K-2"]),
        ("\u{00E4}", vec!["K-1", "K-2"]),
        ("\u{200B}", vec![]),
    ] {
        assert_eq!(keyword_keys(fixture, keyword).await, expected, "{keyword}");
    }
}

async fn assert_script_keywords(fixture: &Fixture) {
    fixture.space().await;
    let entries = [
        (
            "K-1",
            ["\u{9000}\u{6B3E}", "\u{6D41}\u{7A0B}", "\u{53D1}\u{7968}"],
        ),
        (
            "K-2",
            ["\u{6771}\u{4EAC}", "\u{30AC}\u{30B9}", "\u{FF21}\u{FF22}"],
        ),
        (
            "K-3",
            ["\u{C11C}\u{C6B8}", "\u{CD9C}\u{C7A5}", "\u{C608}\u{C0B0}"],
        ),
    ];
    for (_, [path, summary, content]) in entries {
        create(&fixture.state, &fixture.person, path, summary, content)
            .await
            .unwrap();
    }
    for (key, words) in entries {
        for word in words {
            let first = word.chars().take(1).collect::<String>();
            for keyword in [first.as_str(), word] {
                assert_eq!(keyword_keys(fixture, keyword).await, [key], "{keyword}");
            }
        }
    }
    assert_eq!(
        keyword_keys(fixture, "\u{FF76}\u{FF9E}\u{FF7D}").await,
        ["K-2"]
    );
    assert_eq!(keyword_keys(fixture, "ab").await, ["K-2"]);
    change(
        &fixture.state,
        &fixture.person,
        Some("\u{D658}\u{BD88}"),
        None,
        1,
    )
    .await
    .unwrap();
    assert_eq!(keyword_keys(fixture, "\u{D658}\u{BD88}").await, ["K-1"]);
    assert!(keyword_keys(fixture, "\u{53D1}\u{7968}").await.is_empty());
}

async fn keyword_keys(fixture: &Fixture, keyword: &str) -> Vec<String> {
    let filters = KnowledgeFilters::new(None, Some(keyword.to_owned())).unwrap();
    let listed = list_knowledge(&fixture.state, &fixture.person, SPACE, page(), filters)
        .await
        .unwrap();
    let mut keys: Vec<_> = listed
        .items
        .into_iter()
        .map(|item| item.key.unwrap())
        .collect();
    keys.sort();
    keys
}

pub(super) async fn create(
    state: &LibraryState,
    caller: &Caller,
    name: &str,
    summary: &str,
    content: &str,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                caller,
                SPACE,
                NewKnowledgeEntry::new(
                    name.to_owned(),
                    None,
                    summary.to_owned(),
                    content.to_owned(),
                )?,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(written.entry)
}

async fn change(
    state: &LibraryState,
    caller: &Caller,
    content: Option<&str>,
    summary: Option<&str>,
    version: i64,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let changes = KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        summary.map(str::to_owned),
        content.map(str::to_owned),
        None,
    )?;
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(target()?, version)?,
                changes,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(written.entry)
}

#[tokio::test]
async fn derived_title_follows_heading_and_path_while_author_name_stays_sqlite() {
    with_sqlite(async |fixture, _| assert_derived_title_rules(fixture).await).await;
}

#[tokio::test]
async fn derived_title_follows_heading_and_path_while_author_name_stays_postgres() {
    with_postgres(assert_derived_title_rules).await;
}

async fn assert_derived_title_rules(fixture: &Fixture) {
    fixture.space().await;
    let body = "# Prices include VAT\nAll prices include tax.";
    let (state, person) = (&fixture.state, &fixture.person);
    let created = create(state, person, "prices-include-vat", "Tax note", body)
        .await
        .unwrap();
    assert_eq!(created.name, "Prices include VAT");
    let listed = list_knowledge(state, person, SPACE, page(), no_filters())
        .await
        .unwrap();
    assert_eq!(listed.items[0].name, "Prices include VAT");
    let renamed = rename_entry(state, person, "vat-prices", 1).await.unwrap();
    assert_eq!(renamed.name, "Vat prices");
    let v = renamed.version.unwrap();
    let restored = rename_entry(state, person, "prices-include-vat", v)
        .await
        .unwrap();
    assert_eq!(restored.name, "Prices include VAT");
    let v = restored.version.unwrap();
    let named = set_name(
        state,
        person,
        DisplayNameChange::Set("Custom VAT note".to_owned()),
        v,
    )
    .await
    .unwrap();
    assert_eq!(named.name, "Custom VAT note");
    let kept = rename_entry(state, person, "vat-guide", named.version.unwrap())
        .await
        .unwrap();
    assert_eq!(kept.name, "Custom VAT note");
    let back = rename_entry(state, person, "prices-include-vat", kept.version.unwrap())
        .await
        .unwrap();
    assert_eq!(back.name, "Custom VAT note");
    let back_v = back.version.unwrap();
    let cleared = set_name(state, person, DisplayNameChange::Clear, back_v)
        .await
        .unwrap();
    assert_eq!(cleared.name, "Prices include VAT");
    assert_eq!(cleared.version, Some(back_v + 1));
    let unicode = create(state, person, "straße", "Road note", "# STRASSE\nRoad.")
        .await
        .unwrap();
    assert_eq!(unicode.name, "STRASSE");
    let cr = create(
        state,
        person,
        "vat-note",
        "Tax note",
        "# Vat NOTE\rTax note",
    )
    .await
    .unwrap();
    assert_eq!(cr.name, "Vat NOTE");
}

fn no_filters() -> KnowledgeFilters {
    KnowledgeFilters::new(None, None).unwrap()
}

async fn rename_entry(
    state: &LibraryState,
    caller: &Caller,
    to: &str,
    version: i64,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let KnowledgeWriteOutcome::Direct(entry) = state
        .run_write(async |write| {
            move_knowledge_entry(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(target()?, version)?,
                to.to_owned(),
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(entry)
}

async fn set_name(
    state: &LibraryState,
    caller: &Caller,
    display_name: DisplayNameChange,
    version: i64,
) -> Result<KnowledgeEntry, KnowledgeError> {
    let changes = KnowledgeChanges::new(None, display_name, None, None, None)?;
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| {
            change_knowledge_entry(
                write,
                caller,
                SPACE,
                VersionedKnowledgeTarget::new(target()?, version)?,
                changes,
            )
            .await
        })
        .await?
    else {
        return Err(anyhow::anyhow!("expected direct knowledge entry").into());
    };
    Ok(written.entry)
}

fn target() -> Result<KnowledgeTarget, KnowledgeInputError> {
    KnowledgeTarget::new(None, Some("K-1".to_owned()))
}

#[tokio::test]
async fn knowledge_content_write_on_missing_tenant_returns_not_found() {
    with_sqlite(async |fixture, _| {
        let mut missing = fixture.person.clone();
        missing.tenant_id = Uuid::now_v7().to_string();
        let edit = change(&fixture.state, &missing, Some("Updated"), None, 1)
            .await
            .unwrap_err();
        assert_eq!(edit.code(), "not_found.generic");
        let rollback = fixture
            .state
            .run_write(async |write| {
                roll_back_knowledge_entry(
                    write,
                    &missing,
                    SPACE,
                    VersionedKnowledgeTarget::new(target()?, 1)?,
                    1,
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(rollback.code(), "not_found.generic");
    })
    .await;
}
