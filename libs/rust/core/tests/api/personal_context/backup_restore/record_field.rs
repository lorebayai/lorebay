use std::env;

use lorebay_core::{
    ExportScope, TaskChanges, TaskTitle, change_task, erase_record_field, read_export_content,
    read_task_by_id, resolve_operator_record,
};
use uuid::Uuid;

use super::Snaps;
use crate::agent_file_stores::support::StoreFixture;
use crate::exports::{build_export, fresh_state};
use crate::helpers::{Gates, SPACE, admit, new_task, target, with_local_blob_stores};

#[tokio::test]
async fn backup_restore_replays_record_field_without_overwriting_later_edits() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario(store).await).await;
}

async fn scenario(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let (before_task, _) = snaps.take(&f.database).await;
    let task = new_task(&h.state, &f.agent, "Private words").await;
    let exports = fresh_state(store, Gates::default());
    let export = build_export(store, &exports, &f.person, ExportScope::Space(SPACE)).await;
    let (before_erase, restored) = snaps.take(&f.database).await;
    let record = resolve_operator_record(&f.database, task.task_id.expose())
        .await
        .unwrap();
    h.state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                "title",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&before_erase).await, 1);
    let read = read_task_by_id(&restored, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        read.task
            .title
            .starts_with("Erased by the server's operator")
    );
    let refused = read_export_content(
        &restored,
        &store.streams,
        &f.person,
        &export.id.to_string(),
        None,
    )
    .await;
    assert_eq!(
        refused.err().unwrap().problem().unwrap().code.code,
        "export.voided"
    );
    assert_eq!(snaps.replay(&before_task).await, 1);
    let changes = TaskChanges::builder()
        .title(TaskTitle::try_from("New title".to_owned()).unwrap())
        .build();
    h.state
        .run_write(async |w| change_task(w, &f.agent, target(&task), changes).await)
        .await
        .unwrap();
    snaps.drain(&f.runtime).await;
    let read = read_task_by_id(&h.state, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert_eq!(read.task.title, "New title");
}
