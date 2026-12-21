use lorebay_core::{
    ActorChannel, AgentFileError, Applied, Caller, Config, FileAt, Position, PreviewError,
    consumers, get_file_preview, read_events,
};
use lorebay_storage::{Scope, ScopeKind};
use lorebay_types::Parts;
use sea_orm::TransactionTrait;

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

#[tokio::test]
async fn previews_consumer_takes_the_uploaded_version_and_refuses_missing_refs() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = new_task(&fixture.state, &fixture.agent, "Render source").await;
        let version = start_named(store, &fixture.state, &task, "notes.txt", 2)
            .await
            .unwrap();
        put(store, &task, &version, 0, b"ok".to_vec())
            .await
            .unwrap();
        report(store, &fixture.state, &task, &version, 2)
            .await
            .unwrap();
        let mut event = read_events(&fixture.database, Position::START, 1_000)
            .await
            .unwrap()
            .into_iter()
            .find(|event| event.kind == "file.uploaded")
            .unwrap();
        assert_eq!(event.refs.version, Some(1));
        assert_eq!(
            event.refs.record.as_ref().unwrap().id.to_string(),
            version.file_id
        );
        let consumers = consumers(&Config::default(), &[]);
        let handler = consumers
            .iter()
            .find(|consumer| consumer.name() == "previews")
            .unwrap()
            .after_commit()
            .unwrap();
        let tx = fixture.database.begin().await.unwrap();
        let parts = Parts::default();
        assert!(matches!(
            handler.apply(&tx, &event, &parts, None).await.unwrap(),
            Applied::Done
        ));
        let record = event.refs.record.take();
        assert!(handler.apply(&tx, &event, &parts, None).await.is_err());
        event.refs.record = record;
        event.refs.version = None;
        assert!(handler.apply(&tx, &event, &parts, None).await.is_err());
        tx.rollback().await.unwrap();
    })
    .await;
}
