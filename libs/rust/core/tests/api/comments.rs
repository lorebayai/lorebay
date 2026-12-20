use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    CallTarget, Comment, CommentCall, CommentCallIds, CommentRecordRef, CommentState,
    CommentTarget, KnowledgeWriteOutcome, NewKnowledgeEntry, WriteCall, WriteOperation, Written,
    create_knowledge_entry, list_comments, prepare_comment_call, remove_comment, write_once,
};
use lorebay_http::{
    IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome, RequestDigest, RouteCall,
};
use lorebay_storage::{
    ErasureCause, ErasureRecord, Scope, ScopeKind, covering_tombstones, reapply_journal,
    unjournaled_entries_for_tenant,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::json;
use uuid::Uuid;

use crate::helpers::{
    Fixture, JournalingBlobStore, SPACE, add_test_comment, page, uid, with_postgres, with_sqlite,
};

#[tokio::test]
async fn remove_comment_retries_journaling_and_replays_after_restore() {
    with_sqlite(async |f, _| removal_journal(f).await).await;
    with_postgres(removal_journal).await;
}

async fn removal_journal(f: &Fixture) {
    f.space().await;
    let blobs = Arc::new(JournalingBlobStore::default());
    f.personal_context_erasure
        .attach_journal(f.runtime.clone(), blobs.clone());
    let key = seed_entry(f).await;
    let target = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::Entry(&key),
    };
    let mut removals = Vec::new();
    for keyed in [true, false] {
        let original = add_test_comment(f, target).await;
        let (stored, erasure) = assert_retry_journals(f, target, &original, &blobs, keyed).await;
        removals.push((original, stored, erasure));
    }
    for (original, _, erasure) in &removals {
        restore_comment_before_removal(f, original, erasure).await;
    }
    let before = list_comments(&f.state, &f.person, target, page())
        .await
        .unwrap();
    assert!(
        before
            .items
            .iter()
            .all(|row| row.state == CommentState::Live && row.body.is_some())
    );
    assert_eq!(
        reapply_journal(&f.runtime, blobs.as_ref(), &f.registry)
            .await
            .unwrap(),
        2
    );
    let restored = list_comments(&f.state, &f.person, target, page())
        .await
        .unwrap();
    assert_eq!(restored.items.len(), removals.len());
    for (row, (_, stored, _)) in restored.items.into_iter().zip(removals) {
        assert_eq!(
            serde_json::to_value(row).unwrap(),
            serde_json::to_value(stored).unwrap()
        );
    }
}

async fn seed_entry(f: &Fixture) -> String {
    let entry = f
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &f.person,
                SPACE,
                NewKnowledgeEntry::new(
                    "Release notes".into(),
                    None,
                    "Handoff".into(),
                    "Review the changes.".into(),
                )?,
            )
            .await
        })
        .await
        .unwrap();
    let KnowledgeWriteOutcome::Direct(entry) = entry else {
        panic!("Expected a directly created Knowledge entry")
    };
    entry.entry.key
}

async fn assert_retry_journals(
    f: &Fixture,
    target: CommentTarget<'_>,
    original: &Comment,
    blobs: &JournalingBlobStore,
    keyed: bool,
) -> (Comment, ErasureRecord) {
    let operation = WriteOperation::RemoveComment;
    let expected = prepare_comment_call(
        &f.state,
        &f.person,
        CommentCall {
            target,
            operation,
            number: Some(original.number),
        },
    )
    .await
    .unwrap();
    let key = keyed.then(|| removal_key(f, &expected, original.id));
    let attempt = || attempt_removal(f, target, &expected, key.as_ref(), original.id);

    blobs.set_fail_append(true);
    let error = attempt().await.err().unwrap();
    assert!(format!("{error:#}").contains("journal append failed"));
    let pending =
        unjournaled_entries_for_tenant(&f.database, uid(&f.person.tenant_id), ScopeKind::Record)
            .await
            .unwrap();
    assert_eq!(pending.len(), 1);
    let erasure = pending[0].0.clone();
    blobs.set_fail_append(false);
    match attempt().await.unwrap() {
        Written::Repeated(outcome) => assert_eq!(outcome.erasure_entry_id, Some(erasure.entry_id)),
        Written::First(comment) => assert_eq!(comment.state, CommentState::TextRemoved),
    }
    assert!(
        unjournaled_entries_for_tenant(&f.database, uid(&f.person.tenant_id), ScopeKind::Record)
            .await
            .unwrap()
            .is_empty()
    );
    let tombstones = covering_tombstones(
        &f.database,
        &[Scope {
            kind: ScopeKind::Record,
            id: original.id,
        }],
    )
    .await
    .unwrap();
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].cause, ErasureCause::Removal);
    let stored = list_comments(&f.state, &f.person, target, page())
        .await
        .unwrap()
        .items
        .pop()
        .unwrap();
    assert_eq!(stored.state, CommentState::TextRemoved);
    assert!(stored.body.is_none() && stored.mentions.is_empty());
    (stored, erasure)
}

async fn attempt_removal(
    f: &Fixture,
    target: CommentTarget<'_>,
    expected: &CommentCallIds,
    key: Option<&KeyedWrite>,
    id: Uuid,
) -> anyhow::Result<Written<Comment>> {
    write_once(
        &f.state,
        WriteCall {
            caller: &f.person,
            keyed: key,
            operation: WriteOperation::RemoveComment,
            target: CallTarget::Space(SPACE),
        },
        async |write| {
            let result = remove_comment(write, &f.person, target, true, expected).await?;
            Ok((
                result.comment,
                RecordedOutcome {
                    status: 200,
                    result_ids: vec![id],
                    erasure_entry_id: result.erasure_entry_id,
                },
            ))
        },
    )
    .await
}

fn removal_key(f: &Fixture, expected: &CommentCallIds, id: Uuid) -> KeyedWrite {
    let call = RouteCall::builder()
        .method("DELETE")
        .route("/comments/{comment}/text")
        .tenant_id(uid(&f.person.tenant_id))
        .object_ids(vec![expected.space_id, expected.record_id, id])
        .build();
    KeyedWrite {
        caller: IdempotencyCaller::Account(uid(f.person.person_id())),
        key: IdempotencyKey::parse(&Uuid::now_v7().to_string()).unwrap(),
        digest: RequestDigest::of(&call, &json!({"confirm":true})).unwrap(),
        call,
        received_at: SystemTime::now(),
    }
}

async fn restore_comment_before_removal(f: &Fixture, comment: &Comment, erasure: &ErasureRecord) {
    f.runtime
        .write(async |tx| {
            // Restore the affected data rows to their state before the removal committed.
            for (table, column, value) in [
                ("purge_rows", "tombstone_id", erasure.tombstone_ids[0]),
                ("erasure_tombstones", "id", erasure.tombstone_ids[0]),
                ("erasure_entries", "id", erasure.entry_id),
                ("scope_keys", "scope_id", comment.id),
            ] {
                tx.execute(
                    &Query::delete()
                        .from_table(Alias::new(table))
                        .and_where(Expr::col(Alias::new(column)).eq(value))
                        .to_owned(),
                )
                .await?;
            }
            tx.execute(
                &Query::update()
                    .table(Alias::new("space_comment"))
                    .values([
                        (Alias::new("state"), Expr::val("live")),
                        (Alias::new("body"), Expr::val(comment.body.clone())),
                        (Alias::new("removed_by"), Expr::val(Option::<Uuid>::None)),
                        (
                            Alias::new("removed_at"),
                            Expr::val(Option::<chrono::DateTime<chrono::Utc>>::None),
                        ),
                    ])
                    .and_where(Expr::col(Alias::new("id")).eq(comment.id))
                    .to_owned(),
            )
            .await?;
            Ok::<_, sea_orm::DbErr>(())
        })
        .await
        .unwrap();
}
