use lorebay_core::{
    Caller, Comment, CommentCall, CommentCallIds, CommentError, CommentRecordRef, CommentReplay,
    CommentState, CommentTarget, KnowledgeChanges, KnowledgeEntry, KnowledgeError,
    KnowledgeFilters, KnowledgeInputError, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState,
    NewComment, NewKnowledgeEntry, PersonRequestContent, PersonRequestSource,
    VersionedKnowledgeTarget, WriteOperation, add_comment, change_knowledge_entry,
    comment_purge_functions, create_knowledge_entry, list_comments, list_knowledge,
    prepare_comment_call, read_knowledge_entry, replay_comment, submit_person_requests,
};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, KeyRange, PurgeClass, PurgeRequest, Scope, ScopeKind,
    erase,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use tokio::sync::mpsc;
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Pause, Records, SPACE, add_test_comment, assert_record_refs, next_pid, page,
    test_comment_count, with_postgres, with_sqlite,
};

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
    let first_sweep = purge_version_comments(fixture, &scope, 1).await;
    assert!(
        first_sweep
            .iter()
            .any(|key| key.ends_with(&old_reply.id.to_string()))
    );
    assert_erased_thread(fixture, target, &first, &surviving_reply).await;
    let second_sweep = purge_version_comments(fixture, &scope, 1).await;
    assert_eq!(second_sweep, vec![format!("comment:{}", first.id)]);
    assert_erased_thread(fixture, target, &first, &surviving_reply).await;
    assert_purged_mentions(fixture, first.id).await;
    assert_eq!(add_test_comment(fixture, target).await.number, 4);
}

async fn assert_purged_mentions(fixture: &Fixture, id: Uuid) {
    let row = fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("mentions"))
                .from(Alias::new("space_comment"))
                .and_where(Expr::col(Alias::new("id")).eq(id)),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        row.try_get::<Option<serde_json::Value>>("", "mentions")
            .unwrap(),
        None
    );
}

fn comment_target(record: CommentRecordRef<'_>) -> CommentTarget<'_> {
    CommentTarget {
        space: SPACE,
        record,
    }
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
    assert_eq!((visible.id, visible.thread), (reply.id, Some(first.number)));
    assert_eq!(visible.version.unwrap().number, 2);
}

async fn purge_version_comments(fixture: &Fixture, scope: &Scope, limit: u64) -> Vec<String> {
    let function = comment_purge_functions()
        .into_iter()
        .find(|f| f.scope_kind() == scope.kind && f.cause() == ErasureCause::Deletion)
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
        assert_rule_change_record(&records).unwrap();
    })
    .await;
}

fn assert_rule_change_record(records: &Records) -> anyhow::Result<()> {
    let records = records.lock().map_err(|error| anyhow::anyhow!("{error}"))?;
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].len(), 1);
    let record = &records[0][0];
    assert_eq!(record.operation, WriteOperation::RuleKnowledge);
    assert_eq!(
        serde_json::json!(record.metadata),
        serde_json::json!({"before":{"rule":false},"after":{"rule":true}})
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
        assert_eq!(
            serde_json::to_value(read).unwrap(),
            serde_json::to_value(changed).unwrap()
        );
        assert_eq!(
            records.lock().unwrap()[0][0].operation,
            WriteOperation::ChangeKnowledgeEntry
        );
        assert_record_refs(&records, &fixture.person.tenant_id, "knowledge");
    })
    .await;
}

#[tokio::test]
async fn list_knowledge_matches_keyword_when_ascii_case_differs() {
    let invalid = KnowledgeFilters::new(None, Some("Bad\0keyword".to_owned()));
    assert!(matches!(invalid, Err(KnowledgeError::InvalidFilter)));
    with_postgres(async |fixture| {
        fixture.space().await;
        create(
            &fixture.state,
            &fixture.person,
            "BUILD A%_B\\ \u{00C4}",
            "First",
            "Body",
        )
        .await
        .unwrap();
        create(
            &fixture.state,
            &fixture.person,
            "Other",
            "BUILD AxxB/ \u{00E4}",
            "Body",
        )
        .await
        .unwrap();
        create(
            &fixture.state,
            &fixture.person,
            "Third",
            "Summary",
            "BUILD content",
        )
        .await
        .unwrap();
        for (keyword, expected) in [
            ("build", vec!["K-1", "K-2", "K-3"]),
            ("a%_b\\", vec!["K-1"]),
            ("%", vec!["K-1"]),
            ("_", vec!["K-1"]),
            ("\\", vec!["K-1"]),
            ("\u{00C4}", vec!["K-1"]),
            ("\u{00E4}", vec!["K-2"]),
        ] {
            let listed = list_knowledge(
                &fixture.state,
                &fixture.person,
                SPACE,
                page(),
                KnowledgeFilters::new(None, Some(keyword.to_owned())).unwrap(),
            )
            .await
            .unwrap();
            let mut keys: Vec<_> = listed
                .items
                .into_iter()
                .map(|item| item.key.unwrap())
                .collect();
            keys.sort();
            assert_eq!(keys, expected);
        }
    })
    .await;
}

async fn create(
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

fn target() -> Result<KnowledgeTarget, KnowledgeInputError> {
    KnowledgeTarget::new(None, Some("K-1".to_owned()))
}
