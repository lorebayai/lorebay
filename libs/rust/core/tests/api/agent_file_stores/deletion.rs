use std::sync::Arc;

use lorebay_storage::{ErasureCause, Scope, ScopeKind};

use lorebay_core::{
    FileAt, FileDetailBody, FileVersion, FileVersionDeletion, FileVersionState, SearchQuery,
    TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, delete_file_version,
    finish_task, get_file_storage, read_space_file, search_records,
};

use super::uploaded;
use crate::helpers::{SPACE, target, with_blob_stores};

#[tokio::test]
async fn deleted_latest_version_reads_current() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Versioned report").await;
        let first = uploaded(store, &task, b"First").await;
        uploaded(store, &task, b"Second").await;
        f.state
            .run_write(async |write| {
                delete_file_version(
                    write,
                    &f.person,
                    FileAt {
                        space: SPACE,
                        file: &first.key,
                    },
                    FileVersionDeletion {
                        version: 2,
                        reason: "Outdated".into(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap();
        let outline = crate::saved_outline(f, &f.state, &task, None)
            .await
            .unwrap();
        let shelf = outline.header.unwrap().files;
        assert_eq!(shelf.len(), 1);
        assert_eq!(shelf[0].file.version, Some(1));
        let hits = search_records(
            &f.state,
            &f.person,
            &SearchQuery {
                q: "report.bin".into(),
                space: Some(SPACE.into()),
            },
        )
        .await
        .unwrap();
        let hit = hits
            .groups
            .iter()
            .flat_map(|group| &group.items)
            .find(|hit| hit.id == first.file_id)
            .unwrap();
        assert_eq!(hit.version, Some(1));
        let storage = get_file_storage(&f.state, &f.person, SPACE).await.unwrap();
        assert_eq!((storage.current, storage.older), (5, 0));
    })
    .await;
}

#[tokio::test]
async fn deletion_checks_space_access_before_reason() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Private report").await;
        let file = uploaded(store, &task, b"Report").await;
        let (outsider, _) = super::member(fixture, "visitor", &[]).await;
        let refused = fixture
            .state
            .run_write(async |write| {
                delete_file_version(
                    write,
                    &outsider,
                    FileAt {
                        space: SPACE,
                        file: &file.key,
                    },
                    FileVersionDeletion {
                        version: 1,
                        reason: String::new(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "space.not_found");
    })
    .await;
}

#[tokio::test]
async fn deleting_latest_version_restores_kept_version_state_for_task_finish() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Draft recovery").await;
        let first = uploaded(store, &task, b"First").await;
        uploaded(store, &task, b"Second").await;
        f.state
            .run_write(async |write| {
                delete_file_version(
                    write,
                    &f.person,
                    FileAt {
                        space: SPACE,
                        file: &first.key,
                    },
                    FileVersionDeletion {
                        version: 2,
                        reason: "Outdated".into(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(
            current_version_states(store, &first.key).await,
            (Some(FileVersionState::Draft), Some(FileVersionState::Draft))
        );
        let finish = TaskFinishInput::builder()
            .result(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("Done".to_owned()))
                        .build(),
                )
                .unwrap(),
            )
            .ending(TaskEnding::Done)
            .build();
        f.state
            .run_write(async |write| finish_task(write, &f.agent, target(&task), finish).await)
            .await
            .unwrap();
        assert_eq!(
            current_version_states(store, &first.key).await,
            (Some(FileVersionState::Final), Some(FileVersionState::Final))
        );
    })
    .await;
}

#[tokio::test]
async fn deleting_latest_version_on_done_task_restores_kept_version_to_final() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Done recovery").await;
        let first = uploaded(store, &task, b"First").await;
        uploaded(store, &task, b"Second").await;
        let finish = TaskFinishInput::builder()
            .result(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("Done".to_owned()))
                        .build(),
                )
                .unwrap(),
            )
            .ending(TaskEnding::Done)
            .build();
        f.state
            .run_write(async |write| finish_task(write, &f.agent, target(&task), finish).await)
            .await
            .unwrap();
        f.state
            .run_write(async |write| {
                delete_file_version(
                    write,
                    &f.person,
                    FileAt {
                        space: SPACE,
                        file: &first.key,
                    },
                    FileVersionDeletion {
                        version: 2,
                        reason: "Outdated".into(),
                        confirm: true,
                    },
                )
                .await
            })
            .await
            .unwrap();
        assert_eq!(
            current_version_states(store, &first.key).await,
            (Some(FileVersionState::Final), Some(FileVersionState::Final))
        );
    })
    .await;
}

#[tokio::test]
async fn upload_after_latest_deletion_supersedes_kept_version() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Continue recovered draft").await;
        let first = uploaded(store, &task, b"First").await;
        uploaded(store, &task, b"Second").await;
        crate::helpers::delete(&f.state, &f.person, target(&task), &first.key)
            .await
            .unwrap();
        uploaded(store, &task, b"Third").await;
        assert_eq!(
            current_version_states(store, &first.key).await,
            (
                Some(FileVersionState::Draft),
                Some(FileVersionState::Superseded)
            )
        );
    })
    .await;
}

#[tokio::test]
async fn upload_after_latest_purge_supersedes_restored_kept_version() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Continue purged draft").await;
        let first = uploaded(store, &task, b"First").await;
        let second = uploaded(store, &task, b"Second").await;
        let scope = Scope {
            kind: ScopeKind::Version,
            id: second.id.parse().unwrap(),
        };
        let cause = ErasureCause::Erasure;
        super::erase_with_cause(store, scope, cause).await;
        let entitlements = Arc::new(super::StoresRecorded::default());
        super::purge_file_scope(store, &entitlements, &scope, cause).await;
        assert_eq!(
            current_version_states(store, &first.key).await,
            (Some(FileVersionState::Draft), Some(FileVersionState::Draft))
        );
        uploaded(store, &task, b"Third").await;
        assert_eq!(
            current_version_states(store, &first.key).await,
            (
                Some(FileVersionState::Draft),
                Some(FileVersionState::Superseded)
            )
        );
    })
    .await;
}

async fn current_version_states(
    store: &super::support::StoreFixture,
    file: &str,
) -> (Option<FileVersionState>, Option<FileVersionState>) {
    let read = read_space_file(
        &store.fixture.state,
        &store.streams,
        &store.fixture.person,
        FileAt { space: SPACE, file },
        None,
    )
    .await
    .unwrap();
    match read.detail {
        FileDetailBody::Live(detail) => {
            let history = detail.versions.iter().find_map(|version| match version {
                FileVersion::Live {
                    number: 1, state, ..
                } => Some(*state),
                _ => None,
            });
            (detail.file.file.state, history)
        }
        FileDetailBody::Erased(_) => (None, None),
    }
}
