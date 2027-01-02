use std::sync::Arc;

use lorebay_storage::{ErasureCause, Scope, ScopeKind};

use lorebay_core::{
    AgentFileError, AgentFileStore, CreatedTask, FileAt, FileDetailBody, FileVersion,
    FileVersionDeletion, FileVersionState, RemovalConfirmation, ReturnTaskInput, SearchQuery,
    TaskEnding, TaskFinishInput, TaskInclude, TaskReason, TaskResultDraft, TaskResultInput,
    claim_task, delete_file_version, finish_task, get_file_storage, read_space_file, read_task,
    return_task, search_records,
};

use crate::helpers::{Fixture, Gates, change_space_member_role, confirm_delete_file_version, page};

use super::uploaded;
use crate::helpers::{SPACE, delete, preview_delete, target, with_blob_stores};

#[tokio::test]
async fn deleted_latest_version_reads_current() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Versioned report").await;
        let first = super::uploaded_as(
            store,
            (&super::signed_in_person(f), SPACE),
            &task,
            "report.bin",
            b"First",
        )
        .await;
        uploaded(store, &task, b"Second").await;
        remove(store, &f.person, &first.key, (2, "Outdated", true))
            .await
            .unwrap();
        let current = super::live(
            super::read_store_file(store, &f.state, &first.file_id)
                .await
                .unwrap()
                .detail,
        );
        assert_eq!(current.file.file.version, Some(1));
        assert!(current.file.file.agent_id.is_none());
        assert_eq!(current.file.file.summary.as_deref(), Some("Result"));
        assert_current_lists(store, &task, true).await;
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
                        confirm: RemovalConfirmation::Preview,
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
        remove(store, &f.person, &first.key, (2, "Outdated", true))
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
        remove(store, &f.person, &first.key, (2, "Outdated", true))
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
        delete(&f.state, &f.person, target(&task), &first.key)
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

async fn remove(
    store: &super::support::StoreFixture,
    caller: &lorebay_core::Caller,
    file: &str,
    (version, reason, confirm): (i64, &str, bool),
) -> Result<(), AgentFileError> {
    let input = FileVersionDeletion {
        version,
        reason: reason.into(),
        confirm: RemovalConfirmation::Preview,
    };
    if confirm {
        confirm_delete_file_version(
            &store.fixture.state,
            caller,
            FileAt { space: SPACE, file },
            input,
        )
        .await
    } else {
        store
            .fixture
            .state
            .run_write(async |write| {
                delete_file_version(write, caller, FileAt { space: SPACE, file }, input).await
            })
            .await
    }
}

#[tokio::test]
async fn deletion_previews_references_and_keeps_attributed_tombstone() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Release evidence").await;
        let file = uploaded(store, &task, b"Report").await;
        finish_with_file_evidence(store, &task, &file.file_id).await;
        let state = f.state_with(Gates {
            surfaces: vec![lorebay_core::PINS_SURFACE],
            ..Default::default()
        });
        state
            .run_write(async |w| {
                lorebay_core::add_pin(w, &f.person, SPACE, (&file.key, Some(1)), None).await
            })
            .await
            .unwrap();
        let preview = preview_delete(&state, &f.person, &file.key, 1).await;
        assert_eq!(preview.number, 1);
        assert!(!preview.confirmation.is_empty());
        assert_eq!(preview.results.len(), 1);
        assert_eq!(preview.results[0]["task"], task.key);
        assert_eq!(preview.results[0]["task_title"], "Release evidence");
        assert_eq!(preview.results[0]["version"], 1);
        assert_eq!(preview.results[0]["task_id"], *task.task_id.expose());
        assert_eq!(preview.pins.len(), 1);
        assert_eq!(preview.pins[0]["by_name"], "alice");
        assert_eq!(preview.pins[0]["by_former"], false);
        let stale = delete_with_confirmation(&state, &f.person, &file.key, "stale")
            .await
            .unwrap_err();
        assert_eq!(stale.code(), "request.preview_changed");
        remove(store, &f.person, &file.key, (1, "Outdated", true))
            .await
            .unwrap();
        assert_deleted_references(store, &state, &task, &file)
            .await
            .unwrap();
    })
    .await;
}

async fn delete_with_confirmation(
    state: &lorebay_core::LibraryState,
    caller: &lorebay_core::Caller,
    file: &str,
    confirmation: &str,
) -> Result<(), lorebay_core::AgentFileError> {
    state
        .run_write(async |write| {
            delete_file_version(
                write,
                caller,
                FileAt { space: SPACE, file },
                FileVersionDeletion {
                    version: 1,
                    reason: "Outdated".into(),
                    confirm: RemovalConfirmation::Confirmed(confirmation.into()),
                },
            )
            .await
        })
        .await
}

async fn assert_deleted_references(
    store: &super::support::StoreFixture,
    state: &lorebay_core::LibraryState,
    task: &lorebay_core::CreatedTask,
    file: &lorebay_core::AgentFileStore,
) -> anyhow::Result<()> {
    let f = &store.fixture;
    let read = super::read_store_file(store, &f.state, &file.file_id).await?;
    let FileDetailBody::Erased(gone) = read.detail else {
        anyhow::bail!("deleted version is live")
    };
    assert_eq!(gone.tombstone_code, "file_gone.deleted");
    assert_eq!(gone.tombstone_values["by"], "alice");
    assert_eq!(gone.tombstone_values["reason"], "Outdated");
    assert!(gone.tombstone_values["at"].is_string());
    let total = get_file_storage(&f.state, &f.person, SPACE).await?.total;
    assert_eq!(total, 0);
    let refused = super::download(store, file, None)
        .await
        .err()
        .ok_or_else(|| anyhow::anyhow!("expected deleted download refusal"))?;
    assert_eq!(refused.code(), "file.version_deleted");
    let result = f
        .read(task)
        .await
        .task
        .result
        .ok_or_else(|| anyhow::anyhow!("missing task result"))?;
    let tombstone = serde_json::to_value(&result.deliverables[0])?;
    assert_eq!(tombstone["tombstone_code"], "file_gone.deleted");
    let evidence = serde_json::to_value(&result.verified[0])?;
    assert_eq!(
        evidence["evidence_tombstone"]["tombstone_code"],
        "file_gone.deleted"
    );
    let pins = lorebay_core::list_pins(state, &f.person, SPACE, None, page()).await?;
    assert!(pins.items.is_empty());
    assert_current_lists(store, task, false).await;
    Ok(())
}

#[tokio::test]
async fn deletion_refuses_missing_reason_and_non_leads_without_changes() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Kept report").await;
        let file = uploaded(store, &task, b"Report").await;
        let (contributor, _) = super::member(f, "writer", &[SPACE]).await;
        let (viewer, _) = super::member(f, "reader", &[SPACE]).await;
        change_space_member_role(
            &f.state,
            &f.person,
            SPACE,
            "reader",
            lorebay_core::SpaceRole::Viewer,
        )
        .await
        .unwrap();
        for (caller, reason, code) in [
            (&f.person, "", "validation.failed"),
            (&contributor, "Outdated", "access.role_not_allowed"),
            (&viewer, "Outdated", "access.role_not_allowed"),
            (&f.agent, "Outdated", "caller.person_only"),
        ] {
            let refused = remove(store, caller, &file.key, (1, reason, true))
                .await
                .unwrap_err();
            assert_eq!(refused.code(), code);
            let read = super::read_store_file(store, &f.state, &file.file_id)
                .await
                .unwrap();
            assert!(matches!(read.detail, FileDetailBody::Live(_)));
            assert_eq!(
                get_file_storage(&f.state, &f.person, SPACE)
                    .await
                    .unwrap()
                    .total,
                6
            );
        }
    })
    .await;
}

async fn assert_current_lists(
    store: &super::support::StoreFixture,
    task: &lorebay_core::CreatedTask,
    kept: bool,
) {
    let f = &store.fixture;
    let groups = lorebay_core::list_space_files(
        &f.state,
        &f.person,
        SPACE,
        page(),
        lorebay_core::SpaceFileFilters::default(),
    )
    .await
    .unwrap();
    let files =
        lorebay_core::list_task_files(&f.state, &f.person, SPACE, task.task_id.expose(), page())
            .await
            .unwrap();
    if kept {
        assert_eq!(groups.items[0].files[0].file.version, Some(1));
        assert_eq!(files.items[0].file.version, Some(1));
    } else {
        assert!(groups.items.is_empty());
        assert!(files.items.is_empty());
    }
}

#[tokio::test]
async fn deletion_refuses_when_new_result_cites_version_after_preview() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Release evidence").await;
        let file = uploaded(store, &task, b"Report").await;
        let preview = preview_delete(&f.state, &f.person, &file.key, 1).await;
        assert!(preview.results.is_empty());
        finish_with_file_evidence(store, &task, &file.file_id).await;
        let refused = f
            .state
            .run_write(async |write| {
                delete_file_version(
                    write,
                    &f.person,
                    FileAt {
                        space: SPACE,
                        file: &file.key,
                    },
                    FileVersionDeletion {
                        version: 1,
                        reason: "Outdated".into(),
                        confirm: RemovalConfirmation::Confirmed(preview.confirmation),
                    },
                )
                .await
            })
            .await
            .unwrap_err();
        assert!(matches!(refused, AgentFileError::PreviewChanged(_)));
        assert_eq!(refused.code(), "request.preview_changed");
        let read = super::read_store_file(store, &f.state, &file.file_id)
            .await
            .unwrap();
        assert!(matches!(read.detail, FileDetailBody::Live(_)));
    })
    .await;
}

async fn finish_with_file_evidence(
    store: &super::support::StoreFixture,
    task: &lorebay_core::CreatedTask,
    file: &str,
) {
    let evidence = lorebay_core::VerifiedItemInput::builder()
        .what("Report checked")
        .outcome(lorebay_core::VerifiedAgentOutcome::Pass)
        .evidence(Some(file.to_owned()))
        .build();
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Done".to_owned()))
            .verified(vec![evidence])
            .build(),
    )
    .unwrap();
    let finish = TaskFinishInput::builder()
        .result(result)
        .ending(TaskEnding::Done)
        .build();
    let f = &store.fixture;
    f.state
        .run_write(async |w| finish_task(w, &f.agent, target(task), finish).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn result_names_newer_file_in_place_of_deleted_one() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Result slides").await;
        let slides = super::uploaded_named(store, &task, "slides.md", b"v1").await;
        let secret = super::uploaded_named(store, &task, "notes.md", b"erased").await;
        finish_with_file_evidence(store, &task, &slides.file_id).await;
        remove(store, &f.person, &slides.key, (1, "Outdated", true))
            .await
            .unwrap();
        let secret_scope = Scope {
            kind: ScopeKind::Version,
            id: secret.id.parse().unwrap(),
        };
        super::support::erase_with_cause(store, secret_scope, ErasureCause::Erasure).await;
        return_and_claim_task(f, &task).await;
        let v2 = super::uploaded_named(store, &task, "slides.md", b"v2").await;
        assert_result_newer_file(f, &task, &v2).await;
    })
    .await;
}

async fn return_and_claim_task(f: &Fixture, task: &CreatedTask) {
    let ret = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Update slides".to_owned()).unwrap())
        .build();
    f.state
        .run_write(async |w| return_task(w, &f.person, target(task), ret).await)
        .await
        .unwrap();
    f.state
        .run_write(async |w| claim_task(w, &f.agent, target(task)).await)
        .await
        .unwrap();
}

async fn assert_result_newer_file(f: &Fixture, task: &CreatedTask, v2: &AgentFileStore) {
    let results = read_task(
        &f.state,
        &f.person,
        SPACE,
        &task.key,
        Some(TaskInclude::Results(page())),
    )
    .await
    .unwrap()
    .results
    .unwrap();
    let result = &results.items[0].result;
    let deliverables: Vec<_> = result
        .deliverables
        .iter()
        .map(|d| serde_json::to_value(d).unwrap())
        .collect();
    let deleted = deliverables
        .iter()
        .find(|d| d["tombstone_code"] == "file_gone.deleted")
        .unwrap();
    assert_eq!(deleted["newer"]["file_id"], v2.file_id);
    assert_eq!(deleted["newer"]["key"], v2.key);
    assert_eq!(deleted["newer"]["name"], "slides.md");
    assert!(deleted["newer"]["made_at"].is_number());
    assert_eq!(
        deleted["newer"]["agent_id"],
        f.agent.agent_id().unwrap().to_string()
    );
    assert!(deleted["newer"]["agent_name"].is_string());
    let erased = deliverables
        .iter()
        .find(|d| d["tombstone_code"] == "file_gone.erased")
        .unwrap();
    assert!(erased["newer"].is_null());
    let evidence = serde_json::to_value(&result.verified[0]).unwrap();
    assert!(evidence["evidence_tombstone"]["newer"].is_null());
}
