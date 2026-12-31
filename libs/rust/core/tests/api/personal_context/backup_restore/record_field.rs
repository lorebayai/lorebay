use std::env;

use lorebay_core::{
    DecisionInput, ExportScope, TaskChanges, TaskEnding, TaskFinishInput, TaskOutlineContent,
    TaskOutlineInput, TaskResultDraft, TaskResultInput, TaskTitle, change_task, erase_record_field,
    finish_task, read_export_content, read_task_by_id, read_task_outline, resolve_operator_record,
};
use uuid::Uuid;

use super::Snaps;
use crate::agent_file_stores::support::StoreFixture;
use crate::exports::{build_export, fresh_state};
use crate::helpers::{Gates, SPACE, admit, append, new_task, target, with_local_blob_stores};

#[tokio::test]
async fn backup_restore_replays_record_field_without_overwriting_later_edits() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_derived_checkpoint_headline_when_later_checkpoint_exists() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_checkpoint_copy(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_replaced_draft_result_sections() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_replaced_draft_children(store).await).await;
}

async fn scenario_checkpoint_copy(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let task = new_task(&h.state, &f.agent, "Task with checkpoints").await;
    let cp_a = append(&h.state, &f.agent, &task, "Secret checkpoint A").await;
    let (between, restored) = snaps.take(&f.database).await;
    let _cp_b = append(&h.state, &f.agent, &task, "Clean checkpoint B").await;
    let record = resolve_operator_record(&f.database, &cp_a.checkpoint.id)
        .await
        .unwrap();
    h.state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                "headline",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&between).await, 1);
    let read = read_task_by_id(&restored, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        read.task
            .latest_checkpoint
            .unwrap()
            .headline
            .starts_with("Erased by the server's operator")
    );
}

async fn draft_decision(
    state: &lorebay_core::LibraryState,
    f: &crate::helpers::Fixture,
    task: &lorebay_core::CreatedTask,
    next: Option<&str>,
) {
    let draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Secret draft choice")
                    .build(),
            ])
            .next(next.map(str::to_owned))
            .build(),
    )
    .unwrap();
    state
        .run_write(async |w| {
            change_task(
                w,
                &f.agent,
                target(task),
                TaskChanges::builder().result(Some(draft)).build(),
            )
            .await
        })
        .await
        .unwrap();
}

async fn finish_replaced_draft(
    state: &lorebay_core::LibraryState,
    f: &crate::helpers::Fixture,
    task: &lorebay_core::CreatedTask,
) -> String {
    let done = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished".to_owned()))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Secret draft choice")
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    state
        .run_write(async |w| {
            finish_task(
                w,
                &f.agent,
                target(task),
                TaskFinishInput::builder()
                    .result(done)
                    .ending(TaskEnding::Done)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let outline = read_task_outline(
        state,
        &f.person,
        SPACE,
        &task.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    outline
        .objects
        .into_iter()
        .find_map(|o| matches!(o.content, TaskOutlineContent::Result(_)).then_some(o.id))
        .unwrap()
}

async fn scenario_replaced_draft_children(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let task = new_task(&h.state, &f.agent, "Task with draft").await;
    draft_decision(&h.state, f, &task, None).await;
    let (before_replace, restored) = snaps.take(&f.database).await;
    draft_decision(&h.state, f, &task, Some("Follow up")).await;
    let result_id = finish_replaced_draft(&h.state, f, &task).await;
    let record = resolve_operator_record(&f.database, &result_id)
        .await
        .unwrap();
    h.state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                "decisions.1.choice",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&before_replace).await, 1);
    let read = read_task_by_id(&restored, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        read.task.result.unwrap().decisions[0]
            .choice
            .starts_with("Erased by the server's operator")
    );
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
