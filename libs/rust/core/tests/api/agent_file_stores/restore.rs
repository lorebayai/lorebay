use lorebay_core::{
    AgentFileCompleted, CompareFile, FileAt, FileVersion, FileVersionState, SpaceHoldScope,
    archive_space, compare_file, prepare_file_restore, resolve_file_restore, restore_file,
};
use lorebay_storage::{Scope, ScopeKind};
use serde_json::json;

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
async fn restore_publishes_distinct_versions_when_two_copies_are_ready() {
    with_local_blob_stores(async |store| {
        let (task, first) = two_versions(store).await;
        let fixture = &store.fixture;
        finish_with_deliverables(fixture, &task).await;
        let person = signed_in_person(fixture);
        let state = &fixture.state;
        let target = resolve_file_restore(state, &person, at(&first))
            .await
            .unwrap();
        let one = prepare_file_restore(state, &store.streams, &person, target, 1)
            .await
            .unwrap();
        let two = prepare_file_restore(state, &store.streams, &person, target, 2)
            .await
            .unwrap();
        let (one, two) = tokio::try_join!(
            state.run_retrying_write(async |write| restore_file(write, &person, one.clone()).await),
            state.run_retrying_write(async |write| restore_file(write, &person, two.clone()).await),
        )
        .unwrap();
        let mut numbers = [one.agent_file.version, two.agent_file.version];
        numbers.sort();
        assert_eq!(numbers, [Some(3), Some(4)]);
        assert_eq!(one.agent_file.state, Some(FileVersionState::Final));
        assert_eq!(two.agent_file.state, Some(FileVersionState::Final));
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
async fn restore_refuses_working_task() {
    with_local_blob_stores(async |store| {
        let (_, first) = two_versions(store).await;
        assert_restore_refusal(store, &first, "task.state_invalid").await;
    })
    .await;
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
async fn restore_names_leads_when_agent_asks() {
    with_local_blob_stores(async |store| {
        let (_, first) = two_versions(store).await;
        let fixture = &store.fixture;
        let error = resolve_file_restore(&fixture.state, &fixture.agent, at(&first))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "caller.person_only");
        assert!(error.to_string().contains("alice"));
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
