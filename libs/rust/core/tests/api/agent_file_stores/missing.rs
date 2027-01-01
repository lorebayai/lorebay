use lorebay_core::{
    AgentFileCompleted, AgentFileError, AgentFileName, AgentFileTextError, CreatedTask,
    NewAgentFile, NewAgentFileStore, start_agent_file_store,
};

use super::support::{StoreFixture, put, report};
use super::with_local_blob_stores;
use crate::helpers::target;

async fn store_without_description(
    store: &StoreFixture,
    task: &CreatedTask,
    name: &str,
    capture: bool,
    bytes: &[u8],
) -> Result<AgentFileCompleted, AgentFileError> {
    let file = NewAgentFile::builder()
        .file_name(AgentFileName::try_from(name.to_owned()).unwrap())
        .capture(capture)
        .build();
    let started = store
        .fixture
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &store.streams,
                &store.fixture.agent,
                target(task),
                NewAgentFileStore {
                    file,
                    size: bytes.len() as u64,
                },
            )
            .await
        })
        .await?;
    put(store, task, &started, 0, bytes.to_vec()).await?;
    report(
        store,
        &store.fixture.state,
        task,
        &started,
        bytes.len() as u64,
    )
    .await
}

#[tokio::test]
async fn agent_file_description_is_optional_for_images_and_captures_only() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Missing fields").await;

        let png = [137_u8, 80, 78, 71, 13, 10, 26, 10];
        let image = store_without_description(store, &task, "hero.png", false, &png)
            .await
            .unwrap();
        assert_eq!(
            image.missing,
            [
                "a description of hero.png",
                "a text rendition of hero.png, if its words matter",
            ]
        );

        let copy = store_without_description(store, &task, "page.txt", true, b"Captured")
            .await
            .unwrap();
        assert!(copy.missing.is_empty());

        let err = store_without_description(store, &task, "notes.txt", false, b"Plain")
            .await
            .unwrap_err();
        assert_eq!(err.code(), "validation.failed");
        assert!(matches!(
            err,
            AgentFileError::Text {
                field: "description",
                error: AgentFileTextError::Empty,
            }
        ));
    })
    .await;
}
