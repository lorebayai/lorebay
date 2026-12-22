use lorebay_core::{ActorChannel, AgentFileError, Caller, FileAt, PreviewError, get_file_preview};
use lorebay_storage::{Scope, ScopeKind};

use super::support::{erase_scope, put, report, start_named};
use crate::helpers::{Gates, SPACE, new_task, with_blob_stores};

#[tokio::test]
async fn get_file_preview_refuses_an_erased_version() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                previews: true,
                ..Gates::default()
            },
        );
        let task = new_task(&state, &fixture.agent, "Preview versions").await;
        let mut versions = Vec::new();
        for _ in 0..2 {
            let version = start_named(store, &state, &task, "notes.txt", 2)
                .await
                .unwrap();
            put(store, &task, &version, 0, b"ok".to_vec())
                .await
                .unwrap();
            report(store, &state, &task, &version, 2).await.unwrap();
            versions.push(version);
        }
        let browser = Caller {
            channel: Some(ActorChannel::Web),
            ..fixture.person.clone()
        };
        let at = FileAt {
            space: SPACE,
            file: &versions[0].file_id,
        };
        let first = get_file_preview(&state, &browser, "team", at.clone(), "1")
            .await
            .unwrap();
        assert_eq!(first.state, "preparing");
        erase_scope(
            store,
            Scope {
                kind: ScopeKind::Version,
                id: first.version_id,
            },
        )
        .await;
        for selected in ["1".to_owned(), first.version_id.to_string()] {
            assert!(matches!(
                get_file_preview(&state, &browser, "team", at.clone(), &selected).await,
                Err(PreviewError::File(AgentFileError::NotFound))
            ));
        }
        assert_eq!(
            get_file_preview(&state, &browser, "team", at, "2")
                .await
                .unwrap()
                .state,
            "preparing"
        );
    })
    .await;
}
