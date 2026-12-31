use lorebay_core::archive_space;
use lorebay_core::{
    AgentFileCompleted, CompareFile, FileAt, FileDetailBody, FileTrimStart, FileVersion,
    FileVersionState, SpaceHoldScope, TRIM_SURFACE, compare_file, plan_file_trim,
    prepare_file_restore, read_space_file_detail, resolve_file_restore, restore_file,
    start_file_trim,
};
use lorebay_storage::{Scope, ScopeKind};
use serde_json::json;
use uuid::Uuid;

use super::{
    AgentFileStore, CreatedTask, SPACE, StoreFixture, bytes, download, erase_scope,
    finish_with_deliverables, signed_in_person, store_supporting_file, with_local_blob_stores,
};
use super::{Gates, StoresRecorded, TENANT_ID, hold_for_review};
use std::sync::Arc;

use crate::helpers::{delete, delete_file_version, target};

#[tokio::test]
async fn restore_adds_final_copy_and_preserves_result_version() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        finish_with_deliverables(&store.fixture, &task).await;
        let restored = restore(store, &first).await;
        assert_eq!(restored.agent_file.version, Some(3));
        assert_eq!(restored.agent_file.state, Some(FileVersionState::Final));
        assert_eq!(restored.agent_file.restored_from_version, Some(1));
        assert_eq!(
            bytes(download(store, &first, None).await.unwrap()).await,
            b"First draft\n"
        );
        let result = store.fixture.read(&task).await.task.result.unwrap();
        let deliverable = serde_json::to_value(&result.deliverables[0]).unwrap();
        assert_eq!(deliverable["version"], 2);
    })
    .await;
}

#[tokio::test]
async fn restore_keeps_copy_after_source_erasure() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        finish_with_deliverables(&store.fixture, &task).await;
        let restored = restore(store, &first).await;
        let source = Scope {
            kind: ScopeKind::Version,
            id: first.id.parse().unwrap(),
        };
        erase_scope(store, source).await;
        let latest = download(store, &first, None).await.unwrap();
        assert_eq!(restored.agent_file.version, Some(3));
        assert_eq!(bytes(latest).await, b"First draft\n");
    })
    .await;
}

#[tokio::test]
async fn trim_keeps_earlier_restored_final_version() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let f = &store.fixture;
        finish_with_deliverables(f, &task).await;
        let restored = restore(store, &first).await;
        restore(store, &first).await;
        let state = f.state_with(Gates {
            surfaces: vec![TRIM_SURFACE],
            personal_context_erasure: Some(f.personal_context_erasure.clone()),
            ..Default::default()
        });
        let mut caller = signed_in_person(f);
        caller.account_id = Some(Uuid::now_v7().to_string());
        let plan = state
            .run_write(async |write| plan_file_trim(write, &caller, SPACE, "Old drafts").await)
            .await
            .unwrap();
        let run = state
            .run_write(async |write| {
                start_file_trim(
                    write,
                    &caller,
                    SPACE,
                    FileTrimStart {
                        plan: plan.plan,
                        reason: "Old drafts".into(),
                        batch: state.settings().core.files.trim.batch,
                    },
                )
                .await
            })
            .await
            .unwrap();
        let earlier = read_space_file_detail(
            &state,
            &caller,
            at(&first),
            restored.agent_file.version.map(|number| number as i64),
        )
        .await
        .unwrap();
        assert!(matches!(earlier, FileDetailBody::Live(_)));
        assert_eq!(plan.versions, 1);
        assert_eq!((run.versions_deleted, run.state.as_str()), (1, "done"));
    })
    .await;
}

#[tokio::test]
async fn compare_marks_lines_of_both_versions() {
    with_local_blob_stores(async |store| {
        let (_, first) = two_versions(store).await;
        let compared = compare_file(
            &store.fixture.state,
            &store.streams,
            &store.fixture.person,
            CompareFile {
                at: at(&first),
                from: 1,
                to: 2,
            },
        )
        .await
        .unwrap();
        assert_eq!(
            compared.difference.as_deref(),
            Some("- First draft\n+ Ready for review\n")
        );
    })
    .await;
}

#[tokio::test]
async fn compare_shows_tombstone_for_erased_side() {
    with_local_blob_stores(async |store| {
        let (_, first) = two_versions(store).await;
        let source = Scope {
            kind: ScopeKind::Version,
            id: first.id.parse().unwrap(),
        };
        erase_scope(store, source).await;
        let compared = compare_file(
            &store.fixture.state,
            &store.streams,
            &store.fixture.person,
            CompareFile {
                at: at(&first),
                from: 1,
                to: 2,
            },
        )
        .await
        .unwrap();
        assert!(matches!(compared.from.version, FileVersion::Erased(gone) if gone.number == 1));
        assert!(compared.from.download.is_none());
        assert!(compared.difference.is_none());
        assert_eq!(
            serde_json::to_value(compared.unavailable).unwrap(),
            json!("deleted")
        );
    })
    .await;
}

#[tokio::test]
async fn restore_refuses_held_space() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let fixture = &store.fixture;
        finish_with_deliverables(fixture, &task).await;
        hold_for_review(
            &fixture.state,
            TENANT_ID,
            SpaceHoldScope::Space(task.space_id),
        )
        .await
        .unwrap();
        assert_restore_refusal(store, &first, "space.held").await;
    })
    .await;
}

#[tokio::test]
async fn restore_refuses_store_that_exceeds_quota() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let fixture = &store.fixture;
        finish_with_deliverables(fixture, &task).await;
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                entitlements: Some(Arc::new(StoresRecorded {
                    refuse_stores: true,
                    ..Default::default()
                })),
                ..Default::default()
            },
        );
        let person = signed_in_person(fixture);
        let target = resolve_file_restore(&state, &person, at(&first))
            .await
            .unwrap();
        let error = prepare_file_restore(&state, &store.streams, &person, target, 1)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "store.limit_reached");
        assert_eq!(
            bytes(download(store, &first, None).await.unwrap()).await,
            b"Ready for review\n"
        );
    })
    .await;
}

#[tokio::test]
async fn deleting_latest_restored_copy_keeps_previous_restore() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let f = &store.fixture;
        finish_with_deliverables(f, &task).await;
        restore(store, &first).await;
        restore(store, &first).await;
        delete(&f.state, &f.person, target(&task), &first.key)
            .await
            .unwrap();
        let read = super::read_space_file(&f.state, &store.streams, &f.person, at(&first), None)
            .await
            .unwrap();
        let current = super::live(read.detail).file.file;
        assert_eq!(current.version, Some(3));
        assert_eq!(current.state, Some(FileVersionState::Final));
        assert_eq!(current.restored_from_version, Some(1));
        assert_eq!(current.added_by.unwrap().id, f.person.person_id());
        assert_eq!(
            bytes(download(store, &first, None).await.unwrap()).await,
            b"First draft\n"
        );
    })
    .await;
}

#[tokio::test]
async fn deleted_source_keeps_attributed_comparison_and_refuses_restore() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let f = &store.fixture;
        finish_with_deliverables(f, &task).await;
        f.state
            .run_write(async |write| {
                delete_file_version(write, &f.person, target(&task), &first.key).await
            })
            .await
            .unwrap();
        let compared = compare_file(
            &f.state,
            &store.streams,
            &f.person,
            CompareFile {
                at: at(&first),
                from: 1,
                to: 2,
            },
        )
        .await
        .unwrap();
        let FileVersion::Erased(gone) = compared.from.version else {
            panic!("deleted source is live")
        };
        assert_eq!(gone.tombstone_code, "file_gone.deleted");
        assert_eq!(gone.tombstone_values["by"], "alice");
        assert_eq!(gone.tombstone_values["reason"], "No longer needed");
        assert!(gone.tombstone_values["at"].is_string());
        assert!(compared.from.download.is_none());
        assert!(compared.difference.is_none());
        assert_eq!(
            serde_json::to_value(compared.unavailable).unwrap(),
            json!("deleted")
        );
        assert_restore_refusal(store, &first, "file.version_deleted").await;
    })
    .await;
}

async fn assert_restore_refusal(store: &StoreFixture, file: &AgentFileStore, code: &str) {
    let fixture = &store.fixture;
    let person = signed_in_person(fixture);
    let target = resolve_file_restore(&fixture.state, &person, at(file))
        .await
        .unwrap();
    let error = prepare_file_restore(&fixture.state, &store.streams, &person, target, 1)
        .await
        .unwrap_err();
    assert_eq!(error.code(), code);
}

async fn two_versions(store: &StoreFixture) -> (CreatedTask, AgentFileStore) {
    let fixture = &store.fixture;
    fixture.space().await;
    let task = fixture.task("Write the handoff").await;
    let first = store_supporting_file(
        fixture,
        &store.streams,
        &task,
        "handoff.md",
        b"First draft\n",
    )
    .await;
    store_supporting_file(
        fixture,
        &store.streams,
        &task,
        "handoff.md",
        b"Ready for review\n",
    )
    .await;
    (task, first)
}

async fn restore(store: &StoreFixture, file: &AgentFileStore) -> AgentFileCompleted {
    let fixture = &store.fixture;
    let person = signed_in_person(fixture);
    let target = resolve_file_restore(&fixture.state, &person, at(file))
        .await
        .unwrap();
    let copy = prepare_file_restore(&fixture.state, &store.streams, &person, target, 1)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| restore_file(write, &person, copy).await)
        .await
        .unwrap()
}

fn at(file: &AgentFileStore) -> FileAt<'_> {
    FileAt {
        space: SPACE,
        file: &file.file_id,
    }
}

#[tokio::test]
async fn restore_refuses_archived_space() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let fixture = &store.fixture;
        finish_with_deliverables(fixture, &task).await;
        archive_space(&fixture.state, &fixture.person, SPACE, true)
            .await
            .unwrap();
        assert_restore_refusal(store, &first, "space.archived").await;
    })
    .await;
}

#[tokio::test]
async fn resolve_file_restore_refuses_agent() {
    with_local_blob_stores(async |store| {
        let (_, first) = two_versions(store).await;
        let fixture = &store.fixture;
        let error = resolve_file_restore(&fixture.state, &fixture.agent, at(&first))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "caller.person_only");
    })
    .await;
}
