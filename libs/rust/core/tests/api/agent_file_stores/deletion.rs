use lorebay_core::{
    FileAt, FileVersionDeletion, SearchQuery, delete_file_version, get_file_storage, search_records,
};

use super::uploaded;
use crate::helpers::{SPACE, with_blob_stores};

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
