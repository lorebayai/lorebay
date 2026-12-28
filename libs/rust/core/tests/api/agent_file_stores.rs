use std::env;
use std::iter::once;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use futures_util::{TryStreamExt, future::BoxFuture};
use lorebay_core::{
    AGENT_WRITE_WINDOW, AgentStorage, ChangeConsumer, Event, EventLog, EventWake, FILE_BYTES_FREED,
    FILE_STORE_ENDED, PersonDetails, PersonStorage, Position, Refs, SpaceAccessError,
    SpaceHoldScope, StorageOrigin, StorageTotals, archive_space, change_person, read_events,
    remove_agent, remove_person, space_storage_in, tenant_storage_in,
};
use lorebay_core::{
    AgentFile, AgentFileError, AgentFileName, AgentFileRead, AgentFileRole, AgentFileStore,
    AgentFileSummary, AgentFileText, AgentFileTextError, ByteRange, CallTarget, Caller, Comment,
    CommentError, CommentRecordRef, CommentTarget, CreatedTask, FILE_LINKED, FileAt, FileSettings,
    FileStreams, FileVersionState, LibraryState, LinkAddress, LinkAudience, LinkRole, LinkText,
    NewAgentFile, NewAgentFileLink, NewAgentFileStore, NewSpace, NotePassageInput, OpenNoteInput,
    PART_MIN_SIZE, PageOptions, ResultDeliverable, Space, SpaceFileFilters, StartedAgentFile,
    StorePart, StoreReport, TargetKind, TaskEnding, TaskFinishInput, TaskOutlineInput,
    TaskOutlineTextInput, TaskResultDraft, TaskResultInput, TenantDetails, TenantKind,
    TombstoneDeliverableRole, WriteOperation, authorize_repeat, change_tenant, complete_agent_file,
    create_space, create_space_as_owner, create_task, delete_agent_file, delete_task,
    delete_tenant, finish_task, get_file_storage, link_agent_file, list_comments, list_space_files,
    list_task_files, parse_link_status_at, prepare_agent_file_report, put_agent_file_part,
    read_agent_file, read_agent_file_content, read_linked_agent_file, read_space, read_space_file,
    read_started_agent_file, read_task, read_task_outline, read_task_outline_text,
    report_agent_file, resolve_result_passages, start_agent_file_store, tenants_by_id,
};
use lorebay_core::{
    FILE_SEARCH_SURFACE, FileMatchPlace, FileSearchPage, FileSearchQuery, FileSearchSort,
    search_space_files,
};
use lorebay_http::MemoryRateLimitStore;
use lorebay_http::PageSizes;
use lorebay_jobs::{InProcessLeases, Job, JobLimits, JobRunner, ProcessRole, RunnerSettings};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    DeletionLate, Erasure, ErasureCause, ErasureParts, Location, ObjectKind, PurgeClass,
    PurgeRequest, Root, Scope, ScopeKind, erase, sealed_len,
};
use lorebay_types::{Parts, Sha256};
use png::{ColorType, Encoder};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Records, RefuseRead, SPACE, TENANT_ID, add_test_comment, assert_read_refusal,
    change_space_member_role, delete, new_task, new_task_in_space, page, target,
    test_comment_count, wait_for_events, with_blob_stores, with_local_blob_stores, with_postgres,
    with_postgres_blob_store, with_sqlite,
};
use super::task_claims::StepClock;
use crate::space_hold::{hold_for_review, review_hold};
use support::{
    FixedClock, LostPart, StoreFixture, StoresRecorded, body, bytes, create_receipts, data,
    download, erase_scope, erase_with_cause, listing, live, put, put_as, registry, report,
    report_as, start, start_named, start_named_as, storage_receipts, store_registry,
};

mod office_extract;
mod previews;
mod restore;
pub(crate) mod support;

const MIB: usize = 1024 * 1024;

async fn indexed_search_state(store: &StoreFixture, versions: usize) -> LibraryState {
    let state = store.fixture.state_with(Gates {
        surfaces: vec![FILE_SEARCH_SURFACE],
        ..Default::default()
    });
    let jobs = lorebay_core::jobs()
        .into_iter()
        .filter(|job| job.key() == "core.add_file_texts")
        .collect();
    let runner = run_jobs(store, &state, jobs).await;
    wait_for_events(&store.fixture.database, versions, |event| {
        event.kind == "file.text_added"
    })
    .await
    .unwrap();
    runner.stop().await;
    state
}

async fn search(state: &LibraryState, caller: &Caller, q: &str) -> FileSearchPage {
    search_space_files(
        state,
        caller,
        SPACE,
        page(),
        FileSearchQuery {
            q: q.to_owned(),
            sort: FileSearchSort::Best,
            filters: SpaceFileFilters::default(),
        },
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn search_files_finds_visible_text_and_omits_hidden_runs() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Search retained text").await;
        let file = uploaded_named(
            store,
            &task,
            "notes.txt",
            b"Visible launch <!--secretmarker-->notes",
        )
        .await;
        let state = indexed_search_state(store, 1).await;
        let page = search(&state, &fixture.person, "launch").await;
        assert_eq!(page.matches[0].count, 1);
        let hit = &page.items[0].files[0];
        assert_eq!(hit.file.file.id, file.file_id);
        assert_eq!(hit.found.snippet, "Visible launch notes");
        assert_eq!(hit.found.version, Some(1));
        let hidden = search(&state, &fixture.person, "secretmarker").await;
        assert!(hidden.items.is_empty());
        assert!(hidden.matches.is_empty());
    })
    .await;
}

#[tokio::test]
async fn search_files_omits_pdf_text_until_visibility_is_verified() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Search source material").await;
        uploaded_named(
            store,
            &task,
            "reference.pdf",
            include_bytes!("../fixtures/cjk.pdf"),
        )
        .await;
        let plain = uploaded_named(store, &task, "reading.txt", b"Clean page").await;
        let state = indexed_search_state(store, 1).await;
        let answer = search(&state, &fixture.person, "Clean page").await;
        assert_eq!(answer.matches[0].count, 1);
        assert_eq!(answer.items[0].files[0].file.file.id, plain.file_id);
    })
    .await;
}

#[tokio::test]
async fn search_files_limits_extracted_text_to_the_first_megabyte() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Quarterly handbook").await;
        let mut content = b"Handbook entry\n".repeat(70_000);
        content.extend_from_slice(b"tailmarker");
        uploaded_named(store, &task, "notes.txt", &content).await;
        let state = indexed_search_state(store, 1).await;
        let visible = search(&state, &fixture.person, "entry").await;
        assert_eq!(
            visible.items[0].files[0].found.searched_bytes,
            Some(1_000_000)
        );
        let tail = search(&state, &fixture.person, "tailmarker").await;
        assert!(tail.items.is_empty());
        assert!(tail.matches.is_empty());
    })
    .await;
}

#[tokio::test]
async fn search_files_reads_image_rendition_and_description() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Draft diagram").await;
        let state = fixture.state_with(Gates {
            surfaces: vec![FILE_SEARCH_SURFACE],
            ..Default::default()
        });
        let image = search_test_image();
        let size = image.len() as u64;
        let file = NewAgentFile::builder()
            .file_name(AgentFileName::try_from("layout.png".to_owned()).unwrap())
            .summary(AgentFileSummary::try_from("Warehouse layout".to_owned()).unwrap())
            .text(AgentFileText::try_from("Inventory arrows".to_owned()).unwrap())
            .build();
        let store_file = state
            .run_write(async |write| {
                start_agent_file_store(
                    write,
                    &store.streams,
                    &fixture.agent,
                    target(&task),
                    NewAgentFileStore { file, size },
                )
                .await
            })
            .await
            .unwrap();
        put(store, &task, &store_file, 0, image).await.unwrap();
        report(store, &state, &task, &store_file, size)
            .await
            .unwrap();
        let rendition = search(&state, &fixture.person, "inventory").await;
        assert!(matches!(
            rendition.items[0].files[0].found.place,
            FileMatchPlace::Rendition
        ));
        assert_eq!(
            rendition.items[0].files[0].file.file.text.as_deref(),
            Some("Inventory arrows")
        );
        let description = search(&state, &fixture.person, "warehouse").await;
        assert!(matches!(
            description.items[0].files[0].found.place,
            FileMatchPlace::Description
        ));
        let raw_image = search(&state, &fixture.person, "rasteronly").await;
        assert!(raw_image.items.is_empty());
        assert!(raw_image.matches.is_empty());
    })
    .await;
}

fn search_test_image() -> Vec<u8> {
    let mut image = Vec::new();
    let mut encoder = Encoder::new(&mut image, 1, 1);
    encoder.set_color(ColorType::Grayscale);
    encoder
        .add_text_chunk("Comment".to_owned(), "rasteronly".to_owned())
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0]).unwrap();
    writer.finish().unwrap();
    image
}

#[tokio::test]
async fn search_files_finds_link_fields() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Reference material").await;
        let file = uploaded_named(store, &task, "manifest.txt", b"Shipping schedule").await;
        let state = fixture.state_with(Gates {
            surfaces: vec![FILE_SEARCH_SURFACE],
            ..Default::default()
        });
        let input = NewAgentFileLink::builder()
            .address(
                LinkAddress::try_from("https://blueprint.example.test/view".to_owned()).unwrap(),
            )
            .title(LinkText::try_from("Delivery checklist".to_owned()).unwrap())
            .summary(AgentFileSummary::try_from("Packing instructions".to_owned()).unwrap())
            .version(LinkText::try_from("F1".to_owned()).unwrap())
            .build();
        let linked = state
            .run_write(async |write| {
                link_agent_file(write, &fixture.agent, target(&task), input).await
            })
            .await
            .unwrap();
        for word in ["delivery", "packing", "blueprint.example.test"] {
            let answer = search(&state, &fixture.person, word).await;
            assert_eq!(answer.matches[0].count, 1);
            assert_eq!(answer.items[0].files[0].file.file.id, linked.file.id);
            assert_eq!(answer.items[0].files[0].found.version, None);
        }
        let key = search(&state, &fixture.person, "F1").await;
        let hits = &key.items[0].files;
        assert_eq!(hits[0].file.file.id, file.file_id);
        assert_eq!(hits[1].file.file.id, linked.file.id);
        let combined = search(&state, &fixture.person, "F-2 checklist").await;
        assert_eq!(combined.items[0].files[0].file.file.id, linked.file.id);
    })
    .await;
}

#[tokio::test]
async fn search_files_omits_deleted_version_before_purge() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Search older notes").await;
        let older = uploaded_named(store, &task, "notes.txt", b"Older launch draft").await;
        uploaded_named(store, &task, "notes.txt", b"Current approval notes").await;
        let state = indexed_search_state(store, 2).await;
        let old_match = search(&state, &fixture.person, "launch").await;
        assert_eq!(old_match.items[0].files[0].found.version, Some(1));
        erase_scope(store, version_scope(&older)).await;
        let old_match = search(&state, &fixture.person, "launch").await;
        assert!(old_match.items.is_empty());
        assert!(old_match.matches.is_empty());
    })
    .await;
}

#[tokio::test]
async fn search_files_purge_removes_indexed_text() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Archive release notes").await;
        let file = uploaded_named(store, &task, "notes.txt", b"Launch draft").await;
        indexed_search_state(store, 1).await;
        let scope = version_scope(&file);
        // A tombstone hides a result before purge, so search cannot verify physical removal.
        let indexed = Query::select()
            .column(Alias::new("version_id"))
            .from(Alias::new("space_file_text"))
            .and_where(Expr::col(Alias::new("version_id")).eq(scope.id))
            .to_owned();
        assert!(
            fixture
                .database
                .query_one(&indexed)
                .await
                .unwrap()
                .is_some()
        );
        erase_scope(store, scope).await;
        let entitlements = Arc::new(StoresRecorded::default());
        purge_file_scope(store, &entitlements, &scope, ErasureCause::Deletion).await;
        assert!(version_was_scrubbed(store, scope.id).await);
        assert!(
            fixture
                .database
                .query_one(&indexed)
                .await
                .unwrap()
                .is_none()
        );
    })
    .await;
}

#[tokio::test]
async fn search_files_refuses_caller_from_another_organization() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let space = read_space(&fixture.state, &fixture.person, SPACE).await.unwrap();
        let task = fixture.task("Tenant search").await;
        uploaded_named(store, &task, "notes.txt", b"Launch plans").await;
        let state = indexed_search_state(store, 1).await;
        assert_eq!(search(&state, &fixture.person, "launch").await.matches[0].count, 1);
        let outsider = super::isolation::other_tenant(fixture).await;
        let refused = search_space_files(&state, &outsider, &space.id, page(), FileSearchQuery {
            q: "launch".to_owned(), sort: FileSearchSort::Best, filters: SpaceFileFilters::default(),
        }).await.unwrap_err();
        assert!(matches!(refused, lorebay_core::FileSearchError::File(error) if error.code() == "space.not_found"));
    }).await;
}

#[tokio::test]
async fn search_files_omits_matches_refused_by_file_policy() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Search policy").await;
        uploaded_named(store, &task, "notes.txt", b"Launch plans").await;
        let indexed = indexed_search_state(store, 1).await;
        assert_eq!(
            search(&indexed, &fixture.person, "launch").await.matches[0].count,
            1
        );
        let restricted = fixture.state_with(Gates {
            surfaces: vec![FILE_SEARCH_SURFACE],
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_file",
                space_id: None,
            })),
            ..Default::default()
        });
        let page = search(&restricted, &fixture.person, "launch").await;
        assert!(page.items.is_empty());
        assert!(page.matches.is_empty());
    })
    .await;
}

#[tokio::test]
async fn search_files_refuses_agent() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let state = fixture.state_with(Gates {
            surfaces: vec![FILE_SEARCH_SURFACE],
            ..Default::default()
        });
        let refused = search_space_files(&state, &fixture.agent, SPACE, page(), FileSearchQuery {
            q: "launch".to_owned(), sort: FileSearchSort::Best, filters: SpaceFileFilters::default(),
        }).await.unwrap_err();
        assert!(matches!(refused, lorebay_core::FileSearchError::File(error) if error.code() == "caller.person_only"));
    }).await;
}
const SCAN_REFUSALS: &[(&str, &[u8], &str, &str)] = &[
    (
        "launch.env",
        b"one\ntwo\nthree\npassword=secret12".as_slice(),
        "file.secret_found",
        "line 4",
    ),
    (
        "launch.pdf",
        include_bytes!("../fixtures/secret.pdf").as_slice(),
        "file.secret_found",
        "page 2",
    ),
    (
        "locked.pdf",
        include_bytes!("../fixtures/locked.pdf").as_slice(),
        "file.scan_unfinished",
        "encrypted",
    ),
    (
        "broken.pdf",
        b"broken".as_slice(),
        "file.scan_unfinished",
        "as a PDF",
    ),
];

#[tokio::test]
async fn upload_streams_sealed_parts_and_commits() {
    let empty = AgentFileText::try_from(String::new()).unwrap();
    assert_eq!(String::from(empty), "");
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Sealed stream").await;
        let entitlements = Arc::new(StoresRecorded::default());
        let records = Records::default();
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                records: Some(records.clone()),
                entitlements: Some(entitlements.clone()),
                ..Default::default()
            },
        );
        let input = data(11 * MIB + 100);
        let file = start(store, &state, &task, input.len() as u64)
            .await
            .unwrap();
        assert_eq!(
            entitlements.checked.lock().unwrap()[0],
            (
                file.id.parse().unwrap(),
                input.len() as u64,
                fixture.agent.clone()
            )
        );
        upload_in_parts(store, &state, &task, &file, &input).await;
        let prefix = format!("lorebay/tenants/{TENANT_ID}/versions/");
        assert!(listing(store, &prefix).await.is_empty());
        assert_report(store, &state, &task, &file, &input).await;
        assert_eq!(
            *entitlements.settled.lock().unwrap(),
            [(file.id.parse().unwrap(), Some(input.len() as u64))]
        );
        assert!(
            records
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .any(|record| record.operation == WriteOperation::CompleteAgentFile)
        );
        assert_ne!(file.id, file.file_id);
        assert_eq!(fixture.read(&task).await.files[0].id, file.file_id);
        assert_eq!(fixture.read(&task).await.files[0].scanned, Some(false));
        assert_repeat_read(store, &task, &file).await;
        assert_space_file_record(store, &task, &file).await.unwrap();
        let saved = assert_saved_bytes(store, &file, &input).await;
        assert_empty_store(store, &state, &task, &saved).await;
        assert_reversed_file_versions(store, &state, &task, &entitlements).await;
        assert_scanned_versions(store, &task).await;
    })
    .await;
}

#[tokio::test]
async fn download_streams_ranges() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let task = store.fixture.task("Ranges").await;
        let input = data(11 * MIB + 100);
        let file = uploaded(store, &task, &input).await;
        for range in [
            0..10,
            65530..65550,
            (5 * MIB - 10) as u64..(5 * MIB + 10) as u64,
            (10 * MIB - 10) as u64..(10 * MIB + 10) as u64,
            input.len() as u64 - 10..input.len() as u64,
            0..input.len() as u64,
        ] {
            assert_eq!(
                bytes(
                    download(
                        store,
                        &file,
                        Some(ByteRange::FromTo(range.start, range.end - 1))
                    )
                    .await
                    .unwrap()
                )
                .await,
                input[range.start as usize..range.end as usize]
            );
        }
        for range in [
            ByteRange::FromTo(0, input.len() as u64 + 1),
            ByteRange::Suffix(input.len() as u64 + 1),
            ByteRange::From(input.len() as u64),
        ] {
            let content = download(store, &file, Some(range)).await.unwrap();
            assert_eq!(bytes(content).await, input);
        }
        erase_scope(
            store,
            Scope {
                kind: ScopeKind::File,
                id: file.file_id.parse().unwrap(),
            },
        )
        .await;
        assert_eq!(
            download(store, &file, None).await.err().unwrap().code(),
            "file.version_deleted"
        );
        assert_erased_text_read(store, &task).await;
    })
    .await;
}

async fn assert_erased_text_read(store: &StoreFixture, task: &CreatedTask) {
    let txt = uploaded_named(store, task, "erased.txt", b"Hello <!--hide-->world").await;
    let read = read_agent_file(
        &store.fixture.state,
        &store.streams,
        &store.fixture.person,
        &txt.file_id,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        live(read.detail).file.file.text.as_deref(),
        Some("Hello world")
    );
    assert_eq!(read.hidden_runs, Some(1));
    erase_scope(
        store,
        Scope {
            kind: ScopeKind::File,
            id: txt.file_id.parse().unwrap(),
        },
    )
    .await;
    assert_eq!(
        read_agent_file(
            &store.fixture.state,
            &store.streams,
            &store.fixture.person,
            &txt.file_id,
            None,
        )
        .await
        .err()
        .unwrap()
        .code(),
        "file.version_deleted"
    );
}

#[tokio::test]
async fn upload_refuses_over_cap() {
    for error in [
        AgentFileName::try_from("bad\0.txt".to_owned()).err(),
        AgentFileSummary::try_from("Bad\0summary".to_owned()).err(),
        AgentFileText::try_from("Bad\0text".to_owned()).err(),
    ] {
        assert!(matches!(error, Some(AgentFileTextError::NulByte)));
    }
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Caps").await;
        let entitlements = Arc::new(StoresRecorded::default());
        let records = Records::default();
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                records: Some(records.clone()),
                entitlements: Some(entitlements.clone()),
                ..Default::default()
            },
        );
        assert_scan_refusals(store, &state, &task, (&records, &entitlements)).await;
        assert_caps(store, &state, &task, &records, &entitlements).await;
        let before = listing(store, "lorebay/").await;
        let b = start(store, &state, &task, (5 * MIB + 100 * 1024) as u64)
            .await
            .unwrap();
        put(store, &task, &b, 0, vec![1; 5 * MIB]).await.unwrap();
        assert_size_ending(store, &state, &task, &b).await;
        assert_eq!(listing(store, "lorebay/").await, before);
        assert_eq!(
            put(store, &task, &b, 0, vec![1]).await.unwrap_err().code(),
            "file.store_ended"
        );
        assert_eq!(
            report(store, &state, &task, &b, (5 * MIB) as u64)
                .await
                .unwrap_err()
                .code(),
            "file.larger_than_declared"
        );
        assert_eq!(
            *entitlements.settled.lock().unwrap(),
            [(b.id.parse().unwrap(), None)]
        );
        assert_eq!(
            records
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .filter(|r| r.operation == WriteOperation::RefuseAgentFile)
                .count(),
            1
        );
    })
    .await;
}

#[tokio::test]
async fn put_agent_file_part_enforces_alignment_and_retry_bytes() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let task = store.fixture.task("Retry parts").await;
        let file = start(store, &store.fixture.state, &task, (12 * MIB) as u64)
            .await
            .unwrap();
        for size in [65537, 3 * MIB, 5 * MIB + 1] {
            assert_eq!(
                put(store, &task, &file, 0, vec![1; size])
                    .await
                    .unwrap_err()
                    .code(),
                "file.part_misaligned"
            );
            assert_eq!(
                put(store, &task, &file, 0, Vec::new())
                    .await
                    .unwrap()
                    .received,
                0
            );
        }
        assert_part_retry(store, &task, &file).await;
        put(store, &task, &file, (5 * MIB) as u64, vec![3; 7 * MIB])
            .await
            .unwrap();
        report(store, &store.fixture.state, &task, &file, (12 * MIB) as u64)
            .await
            .unwrap();
        assert_eq!(
            bytes(download(store, &file, None).await.unwrap()).await,
            [vec![1; 5 * MIB], vec![3; 7 * MIB]].concat()
        );
        assert_claim_abort(store, &task).await;
    })
    .await;
}

async fn uploaded(store: &StoreFixture, task: &CreatedTask, input: &[u8]) -> AgentFileStore {
    uploaded_named(store, task, "report.bin", input).await
}

async fn uploaded_named(
    store: &StoreFixture,
    task: &CreatedTask,
    name: &str,
    input: &[u8],
) -> AgentFileStore {
    uploaded_as(store, (&store.fixture.agent, SPACE), task, name, input).await
}

#[tokio::test]
async fn read_file_by_id_returns_not_found_after_name_is_reused() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Publish report").await;
        let read = |file| {
            read_space_file(
                &fixture.state,
                &store.streams,
                &fixture.person,
                FileAt { space: SPACE, file },
                Some(1),
            )
        };

        let name = "report.md";
        let first = uploaded_named(store, &task, name, b"original report").await;
        let original = read(&first.file_id).await.unwrap();
        assert_eq!(live(original.detail).file.file.id, first.file_id);
        delete(&fixture.state, &fixture.person, target(&task), &first.key)
            .await
            .unwrap();
        let replacement = uploaded_named(store, &task, name, b"new report").await;

        let path = format!("{}/{name}", task.key);
        let by_name = read(&path).await.unwrap();
        assert_eq!(live(by_name.detail).file.file.id, replacement.file_id);
        assert!(matches!(
            read(&first.file_id).await,
            Err(AgentFileError::NotFound)
        ));
    })
    .await;
}

pub(super) async fn uploaded_as(
    store: &StoreFixture,
    target: (&Caller, &str),
    task: &CreatedTask,
    name: &str,
    input: &[u8],
) -> AgentFileStore {
    let state = &store.fixture.state;
    let size = input.len() as u64;
    let file = start_named_as(store, (state, target.0), task, name, size)
        .await
        .unwrap();
    let mut offset = 0;
    for chunk in input.chunks(5 * MIB) {
        put_as(store, target, &file, offset, chunk.to_vec())
            .await
            .unwrap();
        offset += chunk.len() as u64;
    }
    report_as(store, state, target, &file, size).await.unwrap();
    file
}

#[tokio::test]
async fn orphan_scan_keeps_saved_files() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let task = store.fixture.task("Owned bytes").await;
        let input = data(1000);
        let (file, _) = upload_with_unpublished_object(store, &task, &input).await;
        let (txt_file, text_loc) = upload_sealed_text(store, &task).await;
        let released = previews::record_text(store, &txt_file).await;
        let orphan = Location::new(
            &Root::new("lorebay").unwrap(),
            &Scope {
                kind: ScopeKind::Tenant,
                id: TENANT_ID.parse().unwrap(),
            },
            ObjectKind::Versions,
            uuid::Uuid::now_v7(),
        )
        .unwrap();
        store
            .blobs
            .create(orphan.as_str(), vec![7; 10].into())
            .await
            .unwrap();
        let clock = Arc::new(FixedClock(
            SystemTime::now() + Duration::from_secs(2 * 24 * 3600),
        ));
        let runner = run_jobs(
            store,
            &store.fixture.state,
            lorebay_storage::jobs(
                store.blobs.clone(),
                registry(),
                Root::new("lorebay").unwrap(),
                clock,
                (&StorageSettings::default(), DeletionLate::default()),
            ),
        )
        .await;
        let expected = listing(store, "lorebay/")
            .await
            .into_iter()
            .filter(|location| location != orphan.as_str())
            .collect::<Vec<_>>();
        assert!(expected.contains(&text_loc));
        wait_for_listing(store, "lorebay/", &expected).await;
        assert_eq!(
            bytes(download(store, &file, None).await.unwrap()).await,
            input
        );
        assert_kept_text(store, &txt_file).await;
        previews::read_text(store, &released, &txt_file)
            .await
            .unwrap();
        runner.stop().await;
    })
    .await;
}

async fn assert_kept_text(store: &StoreFixture, file: &AgentFileStore) {
    let read = read_agent_file(
        &store.fixture.state,
        &store.streams,
        &store.fixture.person,
        &file.file_id,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        live(read.detail).file.file.text.as_deref(),
        Some("Kept text\n")
    );
    assert_eq!(read.hidden_runs, Some(1));
}

async fn upload_sealed_text(store: &StoreFixture, task: &CreatedTask) -> (AgentFileStore, String) {
    let txt_input = b"Kept text\n<!--secret-->";
    let txt_file = uploaded_named(store, task, "notes.txt", txt_input).await;
    let texts_locs = listing(store, &format!("lorebay/tenants/{TENANT_ID}/texts/")).await;
    assert_eq!(texts_locs.len(), 1);
    let sealed_text = store
        .blobs
        .read(&texts_locs[0], None, 4096)
        .await
        .unwrap()
        .try_fold(Vec::new(), |mut all, chunk| async move {
            all.extend_from_slice(&chunk);
            Ok(all)
        })
        .await
        .unwrap();
    assert!(
        !sealed_text
            .windows(txt_input.len())
            .any(|window| window == txt_input)
    );
    (txt_file, texts_locs[0].clone())
}

#[tokio::test]
async fn abandoned_stores_end_and_release_their_reservation() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Abandoned").await;
        let entitlements = Arc::new(StoresRecorded::default());
        let records = Records::default();
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                records: Some(records.clone()),
                entitlements: Some(entitlements.clone()),
                ..Default::default()
            },
        );
        let first = start(store, &state, &task, (10 * MIB) as u64)
            .await
            .unwrap();
        put(store, &task, &first, 0, vec![1; 5 * MIB])
            .await
            .unwrap();
        super::helpers::wait_until_after(first.expires_at - 3600 * 1000 + 5).await;
        let second = start(store, &state, &task, 100).await.unwrap();
        let (other_agent, live) = other_tenant_store(store, &state).await;
        let clock = Arc::new(FixedClock(
            SystemTime::UNIX_EPOCH + Duration::from_millis(first.expires_at as u64 + 1),
        ));
        let runner = run_jobs(
            store,
            &state,
            vec![Arc::new(lorebay_core::EndAbandonedStoresJob::new(clock))],
        )
        .await;
        timeout(Duration::from_secs(20), async {
            while entitlements.settled.lock().unwrap().is_empty() {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        runner.stop().await;
        finish_other_tenant_store(store, &other_agent, &live).await;
        assert_abandoned(store, &state, &task, &first, &second).await;
        assert_eq!(
            *entitlements.settled.lock().unwrap(),
            [(first.id.parse().unwrap(), None)]
        );
        assert_task_store_settled(store, &state, &task, &second, &entitlements).await;
        let records = records.lock().unwrap();
        let ended: Vec<_> = records
            .iter()
            .flatten()
            .filter(|r| r.operation == WriteOperation::EndAbandonedStores)
            .collect();
        assert_eq!(ended.len(), 1);
        assert!(ended[0].caller.is_none());
    })
    .await;
}

#[tokio::test]
async fn abandoned_store_sweep_releases_live_reservation_after_covered_store() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Abandoned covered store").await;
        let entitlements = Arc::new(StoresRecorded::default());
        let state = fixture.state_with(Gates {
            entitlements: Some(entitlements.clone()),
            ..Default::default()
        });
        let covered = start(store, &state, &task, 100).await.unwrap();
        let (_, live) = other_tenant_store(store, &state).await;
        assert!(covered.id < live.id);
        erase_fixture_tenant(fixture).await;
        expire_store(store, &state, &live, &entitlements).await;
    })
    .await;
}

async fn other_tenant_store(
    store: &StoreFixture,
    state: &LibraryState,
) -> (Caller, AgentFileStore) {
    let fixture = &store.fixture;
    let other = super::isolation::other_tenant(fixture).await;
    let other_agent = fixture.agent_named(&other, "other-agent").await;
    let other_task = new_task(&fixture.state, &other_agent, "Other live store").await;
    let live = super::helpers::register(state, &store.streams, &other_agent, &other_task).await;
    (other_agent, live)
}

async fn finish_other_tenant_store(store: &StoreFixture, caller: &Caller, file: &AgentFileStore) {
    assert!(matches!(
        read_started_agent_file(&store.fixture.state, caller, &file.id)
            .await
            .unwrap(),
        StartedAgentFile::Open(_)
    ));
    let completed = super::helpers::complete_registered_file(
        &store.fixture.state,
        &store.streams,
        caller,
        file,
    )
    .await;
    assert_eq!(completed.agent_file.id, file.file_id);
}

pub(super) async fn run_jobs(
    store: &StoreFixture,
    state: &LibraryState,
    jobs: Vec<Arc<dyn Job>>,
) -> lorebay_jobs::RunningJobs {
    run_jobs_with(store, job_parts(store, state), jobs).await
}

fn job_parts(store: &StoreFixture, state: &LibraryState) -> Parts {
    let mut parts = Parts::default();
    parts.insert(state.clone());
    parts.insert(state.settings().core.clone());
    parts.insert(store.streams.clone());
    parts
}

pub(super) async fn run_jobs_with(
    store: &StoreFixture,
    parts: Parts,
    jobs: Vec<Arc<dyn Job>>,
) -> lorebay_jobs::RunningJobs {
    JobRunner::start(
        RunnerSettings {
            database: store.runtime.clone(),
            leases: Arc::new(InProcessLeases::default()),
            limits: JobLimits::default(),
            roles: vec![ProcessRole::Work],
            parts: Arc::new(parts),
        },
        jobs,
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn live_tenant_paths_refuse_erased_tenant() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| assert_erased_tenant(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(assert_erased_tenant).await;
    }
}

async fn assert_erased_tenant(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Erased tenant").await;
    erase_fixture_tenant(fixture).await;
    assert_eq!(
        read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
            .await
            .unwrap_err()
            .code(),
        "not_found.generic"
    );
    let title: lorebay_core::TaskTitle = "New task".to_owned().try_into().unwrap();
    assert_eq!(
        fixture
            .state
            .run_write(async |write| create_task(write, &fixture.agent, SPACE, title).await)
            .await
            .unwrap_err()
            .code(),
        "not_found.generic"
    );
    let input = NewSpace::new("New space".to_owned(), None).unwrap();
    assert_eq!(
        fixture
            .state
            .run_write(async |write| create_space(write, &fixture.person, input).await)
            .await
            .unwrap_err()
            .code(),
        "not_found.generic"
    );
    let tx = fixture.database.begin().await.unwrap();
    assert!(
        tenants_by_id(&tx, &[TENANT_ID.to_owned()])
            .await
            .unwrap()
            .is_empty()
    );
    tx.rollback().await.unwrap();
    let details =
        TenantDetails::new("Changed".to_owned(), "team".to_owned().try_into().unwrap()).unwrap();
    assert_eq!(
        fixture
            .state
            .run_write(async |write| change_tenant(
                write,
                Some(&fixture.person),
                TENANT_ID,
                details,
                TenantKind::Org
            )
            .await)
            .await
            .unwrap_err()
            .code(),
        "not_found.generic"
    );
}

async fn erase_fixture_tenant(fixture: &Fixture) {
    let tx = fixture.database.begin().await.unwrap();
    erase(
        &tx,
        &fixture.registry,
        &[Erasure {
            scope: Scope {
                kind: ScopeKind::Tenant,
                id: TENANT_ID.parse().unwrap(),
            },
            tenant_id: Some(TENANT_ID.parse().unwrap()),
            space_id: None,
            cause: ErasureCause::Deletion,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn upload_in_parts(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    file: &AgentFileStore,
    input: &[u8],
) {
    assert_eq!(
        put(store, task, file, 0, Vec::new())
            .await
            .unwrap()
            .received,
        0
    );
    assert_eq!(
        put(store, task, file, 0, input[..5 * MIB].to_vec())
            .await
            .unwrap()
            .received,
        (5 * MIB) as u64
    );
    assert_eq!(
        put(store, task, file, 0, input[..5 * MIB].to_vec())
            .await
            .unwrap()
            .received,
        (5 * MIB) as u64
    );
    assert!(
        matches!(put(store, task, file, (6 * MIB) as u64, vec![1]).await,
        Err(AgentFileError::StoreIncomplete { received }) if received == (5 * MIB) as u64)
    );
    put(
        store,
        task,
        file,
        (5 * MIB) as u64,
        input[5 * MIB..10 * MIB].to_vec(),
    )
    .await
    .unwrap();
    assert!(
        matches!(report(store, state, task, file, (10 * MIB) as u64).await,
        Err(AgentFileError::StoreIncomplete { received }) if received == (10 * MIB) as u64)
    );
    put(
        store,
        task,
        file,
        (10 * MIB) as u64,
        input[10 * MIB..].to_vec(),
    )
    .await
    .unwrap();
}

async fn assert_report(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    file: &AgentFileStore,
    input: &[u8],
) {
    assert_eq!(
        report(store, state, task, file, input.len() as u64 - 1)
            .await
            .unwrap_err()
            .code(),
        "validation.failed"
    );
    assert_eq!(
        report(store, state, task, file, input.len() as u64 + 1)
            .await
            .unwrap_err()
            .code(),
        "file.store_incomplete"
    );
    let result = report(store, state, task, file, input.len() as u64)
        .await
        .unwrap();
    assert_eq!(result.agent_file.scanned, Some(false));
    assert_eq!(result.agent_file.size, Some(input.len() as i64));
    assert_version_hash(&result.agent_file, input);
    assert_eq!(
        report(store, state, task, file, input.len() as u64)
            .await
            .unwrap()
            .agent_file
            .id,
        file.file_id
    );
}

fn assert_version_hash(file: &AgentFile, bytes: &[u8]) {
    let mut hash = Sha256::new();
    hash.update(bytes);
    assert_eq!(file.hash, Some(hash.finish_hex()));
    assert_eq!(file.version, Some(1));
}

async fn assert_saved_bytes(store: &StoreFixture, file: &AgentFileStore, input: &[u8]) -> String {
    let prefix = format!("lorebay/tenants/{TENANT_ID}/versions/");
    let locations = listing(store, &prefix).await;
    assert_eq!(locations.len(), 1);
    let sealed = store
        .blobs
        .read(&locations[0], None, sealed_len(input.len() as u64))
        .await
        .unwrap()
        .try_fold(Vec::new(), |mut all, chunk| async move {
            all.extend_from_slice(&chunk);
            Ok(all)
        })
        .await
        .unwrap();
    assert_eq!(sealed.len() as u64, sealed_len(input.len() as u64));
    assert!(!sealed.windows(256).any(|window| window == &input[..256]));
    assert_eq!(
        bytes(download(store, file, None).await.unwrap()).await,
        input
    );
    locations[0].clone()
}

async fn assert_empty_store(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    saved: &str,
) {
    let prefix = format!("lorebay/tenants/{TENANT_ID}/versions/");
    let empty = start(store, state, task, 0).await.unwrap();
    report(store, state, task, &empty, 0).await.unwrap();
    assert!(
        bytes(download(store, &empty, None).await.unwrap())
            .await
            .is_empty()
    );
    let locations = listing(store, &prefix).await;
    assert_eq!(locations.len(), 2);
    let empty_location = locations
        .iter()
        .find(|location| location.as_str() != saved)
        .unwrap();
    let sealed = store
        .blobs
        .read(empty_location, None, 53)
        .await
        .unwrap()
        .try_fold(0, |len, chunk| async move { Ok(len + chunk.len()) })
        .await
        .unwrap();
    assert_eq!(sealed, 53);
}

async fn assert_reversed_file_versions(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    entitlements: &StoresRecorded,
) {
    let first = start_named(store, state, task, "ordered.txt", 5)
        .await
        .unwrap();
    let second = start_named(store, state, task, "ordered.txt", 6)
        .await
        .unwrap();
    let refused = start_named(store, state, task, "ordered.txt", 17)
        .await
        .unwrap();
    assert_eq!(first.file_id, second.file_id);
    assert_eq!(first.key, refused.key);
    assert!(first.version.is_none() && second.version.is_none());
    put(store, task, &refused, 0, b"password=secret12".to_vec())
        .await
        .unwrap();
    assert_eq!(
        report(store, state, task, &refused, 17)
            .await
            .unwrap_err()
            .code(),
        "file.secret_found"
    );
    for (open, input, number) in [
        (&second, b"second".as_slice(), 1),
        (&first, b"first".as_slice(), 2),
    ] {
        put(store, task, open, 0, input.to_vec()).await.unwrap();
        let saved = report(store, state, task, open, input.len() as u64)
            .await
            .unwrap();
        assert_eq!(saved.agent_file.version, Some(number as u64));
        assert_eq!(saved.agent_file.state, Some(FileVersionState::Draft));
        assert_eq!(saved.agent_file.created_at, saved.agent_file.completed_at);
    }
    let original = read_started_agent_file(state, &store.fixture.agent, &second.id)
        .await
        .unwrap();
    assert!(matches!(original, StartedAgentFile::Completed(file)
        if file.agent_file.version == Some(1)
            && file.agent_file.state == Some(FileVersionState::Superseded)));
    assert_eq!(
        bytes(download(store, &first, None).await.unwrap()).await,
        b"first"
    );
    assert!(entitlements.settled.lock().unwrap().ends_with(&[
        (refused.id.parse().unwrap(), None),
        (second.id.parse().unwrap(), Some(6)),
        (first.id.parse().unwrap(), Some(5)),
    ]));
    assert_version_comments(store, &second).await;
    assert_version_history(store, state, &first.file_id).await;
}

async fn assert_version_history(store: &StoreFixture, state: &LibraryState, file: &str) {
    let read = |version| {
        read_space_file(
            state,
            &store.streams,
            &store.fixture.person,
            FileAt { space: SPACE, file },
            version,
        )
    };
    let latest = serde_json::to_value(read(None).await.unwrap()).unwrap();
    assert_eq!(latest["text"], "first");
    let versions = latest["versions"].as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["number"], 2);
    assert_eq!(versions[0]["hash"], latest["hash"]);
    assert_eq!(versions[0]["created_at"], latest["completed_at"]);
    assert_eq!(versions[0]["author"]["id"], latest["agent_id"]);
    assert_eq!(
        versions[0]["author"]["for"]["id"],
        store.fixture.person.person_id()
    );
    assert_eq!(versions[0]["state"], "draft");
    assert_eq!(versions[0]["scanned"], true);
    assert_eq!(
        versions[1],
        serde_json::to_value(read(Some(1)).await.unwrap()).unwrap()
    );
    assert_eq!(versions[1]["number"], 1);
    assert!(
        versions[1]["tombstone"]
            .as_str()
            .unwrap()
            .starts_with("v1 deleted · ")
    );
    assert_eq!(versions[1]["tombstone_code"], "file_gone.deleted");
    assert_eq!(versions[1]["tombstone_values"]["version"], 1);
    assert!(versions[1]["tombstone_values"]["at"].is_string());
    assert_eq!(
        versions[1]["tombstone_values"].as_object().unwrap().len(),
        2
    );
    assert!(matches!(read(Some(3)).await, Err(AgentFileError::NotFound)));
}

async fn assert_version_comments(store: &StoreFixture, first_version: &AgentFileStore) {
    use lorebay_core::{
        CommentCall, CommentEdit, CommentReplay, edit_comment, prepare_comment_call, replay_comment,
    };
    let fixture = &store.fixture;
    let target = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::File(&first_version.key),
    };
    let (state, person) = (&fixture.state, &fixture.person);
    let root = add_version_comments(fixture, target).await;
    let edit = prepare_comment_call(
        state,
        person,
        CommentCall {
            target,
            operation: WriteOperation::EditComment,
            number: Some(root),
        },
    )
    .await
    .unwrap();
    let edited = state
        .run_write(async |write| {
            edit_comment(
                write,
                person,
                target,
                CommentEdit {
                    number: root,
                    body: "Checked the first output".into(),
                },
                &edit,
            )
            .await
        })
        .await
        .unwrap()
        .comment;
    let replayed = replay_comment(
        state,
        person,
        CommentReplay {
            target,
            operation: WriteOperation::EditComment,
            comment_id: edited.id,
        },
    )
    .await
    .unwrap();
    assert_eq!(replayed.body, edited.body);
    let listed = list_comments(state, person, target, page()).await.unwrap();
    assert_eq!(listed.count, 2);
    assert_eq!(listed.items[1].thread, Some(root));
    assert_eq!(listed.items[0].version.unwrap().number, 1);
    assert_eq!(listed.items[1].version.unwrap().number, 2);
    assert_version_comment_removal(store, target, &edited, first_version).await;
    assert_reply_joins_surviving_thread(fixture, target, root, listed.items[1].number).await;
}

async fn assert_version_comment_removal(
    store: &StoreFixture,
    target: CommentTarget<'_>,
    original: &Comment,
    first_version: &AgentFileStore,
) {
    use lorebay_core::{
        CommentCall, CommentReplay, CommentState, prepare_comment_call, remove_comment,
        replay_comment,
    };
    let (state, person) = (&store.fixture.state, &store.fixture.person);
    let operation = WriteOperation::RemoveComment;
    let call = CommentCall {
        target,
        operation,
        number: Some(original.number),
    };
    let ids = prepare_comment_call(state, person, call).await.unwrap();
    let removed = state
        .run_write(async |write| remove_comment(write, person, target, true, &ids).await)
        .await
        .unwrap()
        .comment;
    assert_eq!(removed.state, CommentState::TextRemoved);
    assert!(removed.body.is_none());
    let version = removed.version.unwrap();
    assert_eq!(version.number, 1);
    assert!(!version.is_latest);
    let replay = CommentReplay {
        target,
        operation,
        comment_id: original.id,
    };
    assert_eq!(
        serde_json::json!(replay_comment(state, person, replay).await.unwrap()),
        serde_json::json!(removed)
    );
    let first_scope = Scope {
        kind: ScopeKind::Version,
        id: first_version.id.parse().unwrap(),
    };
    erase_with_cause(store, first_scope, ErasureCause::Removal).await;
    erase_scope(store, first_scope).await;
    assert!(matches!(
        prepare_comment_call(state, person, call).await,
        Err(CommentError::NotFound)
    ));
    assert!(matches!(
        replay_comment(state, person, replay).await,
        Err(CommentError::NotFound)
    ));
}

async fn assert_reply_joins_surviving_thread(
    fixture: &Fixture,
    target: CommentTarget<'_>,
    root: i64,
    reply: i64,
) {
    use lorebay_core::{CommentCall, CommentState, NewComment, add_comment, prepare_comment_call};
    let (state, person) = (&fixture.state, &fixture.person);
    let ids = prepare_comment_call(
        state,
        person,
        CommentCall {
            target,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    let written = state
        .run_write(async |write| {
            let input = NewComment::builder()
                .body("Checked the second output")
                .version(Some(2))
                .reply_to(Some(reply))
                .build();
            add_comment(write, person, target, input, &ids).await
        })
        .await
        .unwrap();
    assert_eq!(written.comment.thread, Some(root));
    let listed = list_comments(state, person, target, page()).await.unwrap();
    assert_eq!(listed.items[0].state, CommentState::Deleted);
    assert_eq!(listed.items[2].id, written.comment.id);
}

async fn add_version_comments(fixture: &Fixture, target: CommentTarget<'_>) -> i64 {
    use lorebay_core::{CommentCall, NewComment, add_comment, prepare_comment_call};
    let (state, person) = (&fixture.state, &fixture.person);
    let add = prepare_comment_call(
        state,
        person,
        CommentCall {
            target,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    let mut root = None;
    for version in [1, 2] {
        let written = state
            .run_write(async |write| {
                add_comment(
                    write,
                    person,
                    target,
                    NewComment::builder()
                        .body("Check the output")
                        .version(Some(version))
                        .reply_to(root)
                        .build(),
                    &add,
                )
                .await
            })
            .await
            .unwrap()
            .comment;
        assert_eq!(written.version.unwrap().is_latest, version == 2);
        if root.is_none() {
            root = Some(written.number);
        }
    }
    root.unwrap()
}

async fn assert_repeat_read(store: &StoreFixture, task: &CreatedTask, file: &AgentFileStore) {
    let fixture = &store.fixture;
    let state = fixture.state_on(
        &fixture.database,
        Gates {
            entitlements: Some(Arc::new(StoresRecorded {
                refuse_reports: true,
                ..Default::default()
            })),
            ..Default::default()
        },
    );
    assert_eq!(
        report(store, &state, task, file, file.declared_size)
            .await
            .unwrap_err()
            .code(),
        "test.refused"
    );
    authorize_repeat(
        &state,
        &fixture.agent,
        WriteOperation::CompleteAgentFile,
        CallTarget::Object(TargetKind::File, &file.id),
    )
    .await
    .unwrap();
    let started = read_started_agent_file(&state, &fixture.agent, &file.id)
        .await
        .unwrap();
    assert!(matches!(
        started,
        StartedAgentFile::Completed(completed) if completed.agent_file.id == file.file_id
    ));
}

async fn assert_caps(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    records: &Records,
    entitlements: &StoresRecorded,
) {
    let files = FileSettings::default();
    assert_eq!(
        start(store, state, task, files.largest_file + 1)
            .await
            .unwrap_err()
            .code(),
        "file.too_large"
    );
    assert!(entitlements.checked.lock().unwrap().is_empty());
    assert!(records.lock().unwrap().is_empty());
    let a = start(store, state, task, (10 * MIB) as u64).await.unwrap();
    assert_eq!(
        put(store, task, &a, 0, vec![1; files.part_size as usize + 1])
            .await
            .unwrap_err()
            .code(),
        "validation.payload_too_large"
    );
    put(store, task, &a, 0, vec![1; PART_MIN_SIZE as usize])
        .await
        .unwrap();
}

async fn assert_part_retry(store: &StoreFixture, _task: &CreatedTask, file: &AgentFileStore) {
    let wrapper = Arc::new(LostPart {
        inner: store.blobs.clone(),
        fail: AtomicBool::new(true),
        calls: AtomicUsize::new(0),
        aborts: AtomicUsize::new(0),
        erase_on_create: None,
        before_read: None,
    });
    let streams = FileStreams::new(
        wrapper.clone(),
        store.streams.keys.clone(),
        store.streams.root.clone(),
    );
    let part = || StorePart {
        at: FileAt {
            space: SPACE,
            file: &file.file_id,
        },
        store: &file.id,
        offset: 0,
    };
    assert!(
        put_agent_file_part(
            &store.fixture.state,
            &streams,
            &store.fixture.agent,
            part(),
            body(vec![1; 5 * MIB])
        )
        .await
        .is_err()
    );
    assert!(!wrapper.fail.load(Ordering::SeqCst));
    assert!(matches!(
        put_agent_file_part(
            &store.fixture.state,
            &streams,
            &store.fixture.agent,
            part(),
            body(vec![2; 5 * MIB])
        )
        .await,
        Err(AgentFileError::PartChanged { received: 0 })
    ));
    assert_eq!(wrapper.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        put_agent_file_part(
            &store.fixture.state,
            &streams,
            &store.fixture.agent,
            part(),
            body(vec![1; 5 * MIB])
        )
        .await
        .unwrap()
        .received,
        (5 * MIB) as u64
    );
}

async fn wait_for_listing(store: &StoreFixture, prefix: &str, expected: &[String]) {
    let waited = timeout(Duration::from_secs(20), async {
        while listing(store, prefix).await != expected {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        waited.is_ok(),
        "storage jobs did not remove the expected bytes: {waited:?}"
    );
}

async fn assert_abandoned(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    first: &AgentFileStore,
    second: &AgentFileStore,
) {
    assert_eq!(
        put(store, task, first, 0, vec![1])
            .await
            .unwrap_err()
            .code(),
        "file.store_ended"
    );
    assert_eq!(
        report(store, state, task, first, (5 * MIB) as u64)
            .await
            .unwrap_err()
            .code(),
        "file.store_ended"
    );
    assert_eq!(
        put(store, task, second, 0, vec![1; 100])
            .await
            .unwrap()
            .received,
        100
    );
}

async fn assert_size_ending(
    store: &StoreFixture,
    state: &LibraryState,
    _task: &CreatedTask,
    b: &AgentFileStore,
) {
    assert_eq!(
        put_agent_file_part(
            state,
            &store.streams,
            &store.fixture.agent,
            StorePart {
                at: FileAt {
                    space: SPACE,
                    file: &b.file_id
                },
                store: &b.id,
                offset: (5 * MIB) as u64
            },
            body(vec![1; 200 * 1024])
        )
        .await
        .unwrap_err()
        .code(),
        "file.larger_than_declared"
    );
}

async fn assert_claim_abort(store: &StoreFixture, task: &CreatedTask) {
    let file = start(store, &store.fixture.state, task, 100).await.unwrap();
    let before = listing(store, "lorebay/").await;
    let wrapper = Arc::new(LostPart {
        inner: store.blobs.clone(),
        fail: AtomicBool::new(false),
        calls: AtomicUsize::new(0),
        aborts: AtomicUsize::new(0),
        before_read: None,
        erase_on_create: Some((
            store.fixture.database.clone(),
            Scope {
                kind: ScopeKind::File,
                id: file.file_id.parse().unwrap(),
            },
        )),
    });
    let streams = FileStreams::new(
        wrapper.clone(),
        store.streams.keys.clone(),
        store.streams.root.clone(),
    );
    let result = put_agent_file_part(
        &store.fixture.state,
        &streams,
        &store.fixture.agent,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &file.file_id,
            },
            store: &file.id,
            offset: 0,
        },
        body(vec![1; 100]),
    )
    .await;
    assert!(matches!(result, Err(AgentFileError::VersionDeleted { .. })));
    assert_eq!(wrapper.calls.load(Ordering::SeqCst), 0);
    assert_eq!(wrapper.aborts.load(Ordering::SeqCst), 1);
    assert_eq!(listing(store, "lorebay/").await, before);
}

async fn upload_with_unpublished_object(
    store: &StoreFixture,
    task: &CreatedTask,
    input: &[u8],
) -> (AgentFileStore, AgentFileStore) {
    let before = listing(store, "lorebay/tenants/").await.len();
    let saved = uploaded(store, task, input).await;
    let state = store.fixture.state_on(
        &store.fixture.database,
        Gates {
            entitlements: Some(Arc::new(StoresRecorded {
                fail_settle: true,
                ..Default::default()
            })),
            ..Default::default()
        },
    );
    let file = start(store, &state, task, 100).await.unwrap();
    put(store, task, &file, 0, vec![1; 100]).await.unwrap();
    assert_eq!(
        report(store, &state, task, &file, 100)
            .await
            .unwrap_err()
            .code(),
        "server.internal"
    );
    assert_eq!(store.fixture.read(task).await.files.len(), 1);
    assert_eq!(listing(store, "lorebay/tenants/").await.len(), before + 2);
    (saved, file)
}

async fn assert_task_store_settled(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    unfinished: &AgentFileStore,
    entitlements: &StoresRecorded,
) {
    let completed = start(store, state, task, 3).await.unwrap();
    put(store, task, &completed, 0, b"zip".to_vec())
        .await
        .unwrap();
    report(store, state, task, &completed, 3).await.unwrap();
    let mut expected = entitlements.settled.lock().unwrap().clone();
    expected.push((unfinished.id.parse().unwrap(), None));
    state
        .run_write(async |write| delete_task(write, &store.fixture.person, target(task)).await)
        .await
        .unwrap();
    assert_eq!(*entitlements.settled.lock().unwrap(), expected);
    let freed = entitlements.freed.lock().unwrap();
    assert_eq!(freed.len(), 1);
    assert_eq!(freed[0].id.to_string(), completed.id);
    assert_eq!(freed[0].bytes, 3);
}

#[tokio::test]
async fn deleted_tenant_bytes_are_purged_by_row() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Deleted tenant bytes").await;
        let file = uploaded(store, &task, b"Tenant file").await;
        let _txt = uploaded_named(store, &task, "tenant.txt", b"Tenant text").await;
        let finish_done = TaskFinishInput::builder()
            .result(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("Tenant files done".to_owned()))
                        .build(),
                )
                .unwrap(),
            )
            .ending(TaskEnding::Done)
            .build();
        fixture
            .state
            .run_write(async |write| {
                finish_task(write, &fixture.agent, target(&task), finish_done).await
            })
            .await
            .unwrap();
        let prefix = format!("lorebay/tenants/{TENANT_ID}/");
        assert_eq!(listing(store, &format!("{prefix}texts/")).await.len(), 1);
        assert_eq!(listing(store, &prefix).await.len(), 3);
        let unfinished_task = fixture.task("Unfinished upload").await;
        let unfinished = start(store, &fixture.state, &unfinished_task, 100)
            .await
            .unwrap();
        fixture
            .state
            .run_write(async |write| {
                delete_tenant(write, None, TENANT_ID, TenantKind::Org, &registry()).await
            })
            .await
            .unwrap();
        assert_eq!(
            download(store, &file, None).await.unwrap_err().code(),
            "not_found.generic"
        );
        assert_deleted_tenant_store_skipped(store, &unfinished).await;
        let jobs = lorebay_storage::jobs(
            store.blobs.clone(),
            registry(),
            Root::new("lorebay").unwrap(),
            Arc::new(FixedClock(
                SystemTime::now() + Duration::from_secs(2 * 24 * 3600),
            )),
            (&StorageSettings::default(), DeletionLate::default()),
        );
        let runner = run_jobs(store, &fixture.state, jobs).await;
        wait_for_listing(store, &prefix, &[]).await;
        runner.stop().await;
    })
    .await;
}

async fn assert_deleted_tenant_store_skipped(store: &StoreFixture, deleted: &AgentFileStore) {
    let state = &store.fixture.state;
    let (other_agent, live) = other_tenant_store(store, state).await;
    assert!(deleted.id < live.id);
    let clock = Arc::new(FixedClock(
        SystemTime::UNIX_EPOCH + Duration::from_millis(live.expires_at as u64 + 1),
    ));
    let runner = run_jobs(
        store,
        state,
        vec![Arc::new(lorebay_core::EndAbandonedStoresJob::new(clock))],
    )
    .await;
    let ended = timeout(Duration::from_secs(20), async {
        loop {
            if let Err(error) = read_started_agent_file(state, &other_agent, &live.id).await {
                break error.code();
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    runner.stop().await;
    assert_eq!(ended.unwrap(), "file.store_ended");
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "scenario verifies file and task purge counts across both blob stores"
)]
async fn delete_file_and_task_purge_bytes_by_row() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let records = Records::default();
        let state = fixture.recording_state(&records);
        let first = new_task(&state, &fixture.agent, "Delete file").await;
        let second = new_task(&state, &fixture.agent, "Delete task").await;
        let task_ids = {
            let created = records.lock().unwrap();
            [
                created[0][0].refs[0].record.as_ref().unwrap().id,
                created[1][0].refs[0].record.as_ref().unwrap().id,
            ]
        };
        records.lock().unwrap().clear();
        let a = uploaded_named(store, &first, "a.txt", b"File A").await;
        let finish_first = TaskFinishInput::builder()
            .result(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("First deliverable done".to_owned()))
                        .build(),
                )
                .unwrap(),
            )
            .ending(TaskEnding::Done)
            .build();
        state
            .run_write(async |write| {
                finish_task(write, &fixture.agent, target(&first), finish_first).await
            })
            .await
            .unwrap();
        records.lock().unwrap().clear();
        let (b, unfinished) = upload_with_unpublished_object(store, &second, b"File B").await;
        let pdf = include_bytes!("../fixtures/empty.pdf");
        let c = uploaded_named(store, &second, "c.pdf", pdf).await;
        let prefix = format!("lorebay/tenants/{TENANT_ID}/");
        assert_eq!(listing(store, &format!("{prefix}texts/")).await.len(), 2);
        assert_eq!(listing(store, &prefix).await.len(), 6);
        state
            .run_write(async |write| {
                delete_agent_file(write, &fixture.person, target(&first), &a.key).await
            })
            .await
            .unwrap();
        let shown_first = read_task(&state, &fixture.person, SPACE, &first.key, None)
            .await
            .unwrap();
        let deliverables = &shown_first.task.result.as_ref().unwrap().deliverables;
        assert_eq!(deliverables.len(), 1);
        assert!(matches!(
            &deliverables[0],
            ResultDeliverable::Tombstone(tombstone)
                if tombstone.key == a.key
                    && tombstone.name == "a.txt"
                    && tombstone.role == TombstoneDeliverableRole::Requested
                    && tombstone.tombstone.starts_with("v1 deleted by ")
        ));
        state
            .run_write(async |write| delete_task(write, &fixture.person, target(&second)).await)
            .await
            .unwrap();
        assert_eq!(
            download(store, &a, None).await.unwrap_err().code(),
            "agent_file.not_found"
        );
        assert_eq!(
            download(store, &b, None).await.unwrap_err().code(),
            "agent_file.not_found"
        );
        assert_eq!(unfinished.file_id, b.file_id);
        assert_delete_records(&records, fixture, &a, &[b, c], task_ids);
        purge_prefix_and_wait(store, &prefix).await;
    })
    .await;
}

async fn purge_prefix_and_wait(store: &StoreFixture, prefix: &str) {
    let runner = run_jobs(
        store,
        &store.fixture.state,
        lorebay_storage::jobs(
            store.blobs.clone(),
            registry(),
            Root::new("lorebay").unwrap(),
            Arc::new(FixedClock(
                SystemTime::now() + Duration::from_secs(2 * 3600),
            )),
            (&StorageSettings::default(), DeletionLate::default()),
        ),
    )
    .await;
    wait_for_listing(store, prefix, &[]).await;
    runner.stop().await;
}

#[tokio::test]
async fn delete_agent_file_calls_free_bytes_with_who_stored_it() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Free bytes").await;
        let file = uploaded(store, &task, b"stored bytes").await;
        let entitlements = Arc::new(StoresRecorded::default());
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                entitlements: Some(entitlements.clone()),
                ..Default::default()
            },
        );
        let delete = async |caller: &Caller, key: &str| {
            state
                .run_write(async |write| delete_agent_file(write, caller, target(&task), key).await)
                .await
        };
        assert_eq!(
            delete(&fixture.agent, &file.key).await.unwrap_err().code(),
            "caller.person_only"
        );
        assert_eq!(
            delete(&fixture.person, "F-999").await.unwrap_err().code(),
            "agent_file.not_found"
        );
        assert!(entitlements.freed.lock().unwrap().is_empty());
        let transaction = fixture.database.begin().await.unwrap();
        state
            .run_write_in_transaction(&transaction, async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &file.key).await
            })
            .await
            .unwrap();
        transaction.rollback().await.unwrap();
        assert_eq!(fixture.read(&task).await.files.len(), 1);
        entitlements.freed.lock().unwrap().clear();
        delete(&fixture.person, &file.key).await.unwrap();
        let freed = entitlements.freed.lock().unwrap();
        assert_eq!(freed.len(), 1);
        assert_eq!(freed[0].id.to_string(), file.id);
        assert_eq!(freed[0].bytes, 12);
        assert_eq!(freed[0].person_id, fixture.person.person_id);
        assert_eq!(
            freed[0].agent_id,
            Some(fixture.agent.agent().unwrap().parse().unwrap())
        );
    })
    .await;
}

#[tokio::test]
async fn person_file_stays_out_of_the_done_result() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Reference notes").await;
        let person = signed_in_person(fixture);
        let file = open_person_notes(store, &person, &task, "notes.txt").await;
        report_as(store, &fixture.state, (&person, SPACE), &file, 4)
            .await
            .unwrap();
        assert_eq!(
            fixture.read(&task).await.files[0].state,
            Some(FileVersionState::Draft)
        );
        finish_with_deliverables(fixture, &task).await;
        let read = fixture.read(&task).await;
        assert_eq!(read.files[0].id, file.file_id);
        assert_eq!(read.files[0].state, Some(FileVersionState::Final));
        assert!(read.task.result.unwrap().deliverables.is_empty());
    })
    .await;
}

#[tokio::test]
async fn person_file_cannot_supply_a_result_passage() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Reference notes").await;
        let person = signed_in_person(fixture);
        let file = open_person_notes(store, &person, &task, "notes.txt").await;
        report_as(store, &fixture.state, (&person, SPACE), &file, 4)
            .await
            .unwrap();
        let mut result = TaskResultInput::try_new(
            TaskResultDraft::builder()
                .open(vec![
                    OpenNoteInput::builder()
                        .text("Follow up")
                        .passage(
                            NotePassageInput::builder()
                                .file(file.file_id)
                                .quote("note")
                                .build(),
                        )
                        .build(),
                ])
                .build(),
        )
        .unwrap();
        let error = resolve_result_passages(
            (&fixture.state, &store.streams),
            &fixture.agent,
            WriteOperation::AddCheckpoint,
            target(&task),
            &mut result,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code(), "task.passage_not_deliverable");
    })
    .await;
}

#[tokio::test]
async fn person_report_refuses_a_name_taken_during_publication() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Reference notes").await;
        let person = signed_in_person(fixture);
        let file = open_person_notes(store, &person, &task, "notes.txt").await;
        let prepared = prepare_agent_file_report(
            &fixture.state,
            &store.streams,
            &person,
            StoreReport {
                at: None,
                store: &file.id,
                sent: 4,
            },
        )
        .await
        .unwrap();
        let published = uploaded_named(store, &task, "notes.txt", b"Agent notes").await;
        let error = fixture
            .state
            .run_write(async |write| complete_agent_file(write, &person, prepared).await)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "file.store_name_taken");
        let retry = open_person_notes(store, &person, &task, "notes.txt").await;
        let added = report_as(store, &fixture.state, (&person, SPACE), &retry, 4)
            .await
            .unwrap();
        assert_eq!(added.agent_file.file_name.as_deref(), Some("notes-2.txt"));
        let read = fixture.read(&task).await;
        assert!(read.files.iter().any(|file| {
            file.id == published.file_id && file.version == Some(1) && file.agent_id.is_some()
        }));
    })
    .await;
}

#[tokio::test]
async fn planned_task_outlines_show_person_files_before_the_first_chapter() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let parent = fixture.task("Parent task").await;
        let task = super::task_outline::plan_child(fixture, &fixture.state, &parent).await;
        let person = signed_in_person(fixture);
        let file = open_person_notes(store, &person, &task, "notes.txt").await;
        report_as(store, &fixture.state, (&person, SPACE), &file, 4)
            .await
            .unwrap();
        let outline = read_task_outline(
            &fixture.state,
            &fixture.agent,
            SPACE,
            &task.key,
            TaskOutlineInput::builder().build(),
        )
        .await
        .unwrap();
        assert!(outline.chapters.is_empty());
        let files = outline.header.unwrap().files;
        assert_eq!(files[0].file.id, file.file_id);
        let text = read_task_outline_text(
            &fixture.state,
            &fixture.agent,
            target(&task),
            TaskOutlineTextInput::builder().build(),
        )
        .await
        .unwrap();
        assert!(text.chapters.is_empty());
        assert!(text.text.contains("notes.txt"));
    })
    .await;
}

fn signed_in_person(fixture: &Fixture) -> Caller {
    let mut person = fixture.person.clone();
    person.person_sign_in_id = Some(Uuid::now_v7().to_string());
    person
}

async fn open_person_notes(
    store: &StoreFixture,
    person: &Caller,
    task: &CreatedTask,
    name: &str,
) -> AgentFileStore {
    let file = start_named_as(store, (&store.fixture.state, person), task, name, 4)
        .await
        .unwrap();
    put_as(store, (person, SPACE), &file, 0, b"note".to_vec())
        .await
        .unwrap();
    file
}

#[tokio::test]
async fn version_purge_scrubs_person_uploaded_file() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Person file cleanup").await;
        let person = signed_in_person(fixture);
        let file = open_person_notes(store, &person, &task, "notes.txt").await;
        report_as(store, &fixture.state, (&person, SPACE), &file, 4)
            .await
            .unwrap();
        let scope = Scope {
            kind: ScopeKind::Version,
            id: file.id.parse().unwrap(),
        };
        erase_with_cause(store, scope, ErasureCause::Removal).await;
        let entitlements = Arc::new(StoresRecorded::default());
        purge_file_scope(store, &entitlements, &scope, ErasureCause::Removal).await;
        let stub = erased_detail(store, &file).await;
        assert!(stub["tombstone"].is_string());
        assert!(fixture.read(&task).await.files.is_empty());
        assert_eq!(
            entitlements.freed.lock().unwrap()[0].person_id,
            person.person_id
        );
    })
    .await;
}

#[tokio::test]
async fn version_purge_scrubs_payload_and_releases_quota_once() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let entitlements = Arc::new(StoresRecorded::default());
        let input = b"Release notes";
        for cause in [
            ErasureCause::Deletion,
            ErasureCause::Erasure,
            ErasureCause::Removal,
        ] {
            let task = fixture.task("Version cleanup").await;
            let file =
                store_supporting_file(fixture, &store.streams, &task, "release.txt", input).await;
            finish_with_deliverables(fixture, &task).await;
            let scope = Scope {
                kind: ScopeKind::Version,
                id: file.id.parse().unwrap(),
            };
            erase_with_cause(store, scope, cause).await;
            let stub = erased_detail(store, &file).await;
            assert_eq!(stub["number"], 1);
            assert!(stub["tombstone"].is_string());
            assert!(stub["tombstone_code"].is_string());
            assert_eq!(stub["tombstone_values"]["version"], 1);
            assert!(stub["tombstone_values"]["at"].is_string());
            assert_eq!(stub["tombstone_values"].as_object().unwrap().len(), 2);
            assert_eq!(stub.as_object().unwrap().len(), 4);
            let refusal = download(store, &file, None).await.unwrap_err();
            assert_eq!(refusal.code(), "file.version_deleted");
            assert_eq!(refusal.to_string(), stub["tombstone"].as_str().unwrap());
            assert!(fixture.read(&task).await.files.is_empty());
            assert_supporting_tombstone(fixture, &task, &file, &stub).await;
            purge_file_scope(store, &entitlements, &scope, cause).await;
            assert_eq!(erased_detail(store, &file).await, stub);
            assert_supporting_tombstone(fixture, &task, &file, &stub).await;
            let parent = Scope {
                kind: ScopeKind::File,
                id: file.file_id.parse().unwrap(),
            };
            erase_with_cause(store, parent, cause).await;
            purge_file_scope(store, &entitlements, &parent, cause).await;
            assert_eq!(
                download(store, &file, None).await.unwrap_err().code(),
                "agent_file.not_found"
            );
            let freed = entitlements.freed.lock().unwrap();
            let released: Vec<_> = freed.iter().filter(|row| row.id == scope.id).collect();
            assert_eq!(released.len(), 1);
            assert_eq!(released[0].bytes, input.len() as u64);
            assert_eq!(released[0].person_id, fixture.person.person_id);
            assert!(entitlements.settled.lock().unwrap().is_empty());
        }
    })
    .await;
}

async fn assert_supporting_tombstone(
    fixture: &Fixture,
    task: &CreatedTask,
    file: &AgentFileStore,
    stub: &serde_json::Value,
) {
    let deliverables = fixture.read(task).await.task.result.unwrap().deliverables;
    assert!(matches!(
        deliverables.as_slice(),
        [ResultDeliverable::Tombstone(tombstone)]
            if tombstone.key == file.key
                && tombstone.role == TombstoneDeliverableRole::Supporting
                && tombstone.tombstone == stub["tombstone"].as_str().unwrap()
    ));
}

async fn read_store_file(
    store: &StoreFixture,
    state: &LibraryState,
    file: &str,
) -> Result<AgentFileRead, AgentFileError> {
    read_space_file(
        state,
        &store.streams,
        &store.fixture.person,
        FileAt { space: SPACE, file },
        None,
    )
    .await
}

async fn erased_detail(store: &StoreFixture, file: &AgentFileStore) -> serde_json::Value {
    serde_json::to_value(
        read_store_file(store, &store.fixture.state, &file.file_id)
            .await
            .unwrap(),
    )
    .unwrap()
}

async fn purge_file_scope(
    store: &StoreFixture,
    entitlements: &Arc<StoresRecorded>,
    scope: &Scope,
    cause: ErasureCause,
) {
    let function = lorebay_core::file_purge_functions(
        entitlements.clone(),
        store.fixture.state.events().clone(),
    )
    .into_iter()
    .find(|function| function.scope_kind() == scope.kind && function.cause() == cause)
    .unwrap();
    let mut cursor: Option<String> = None;
    loop {
        let tx = store.fixture.database.begin().await.unwrap();
        let step = function
            .purge(
                &tx,
                &PurgeRequest {
                    step_rows: 250,
                    scope,
                    from: cursor.as_deref(),
                    to: None,
                    class: PurgeClass::Hour,
                    part: None,
                },
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        if step.done {
            return;
        }
        let next = step.last_key.unwrap();
        assert!(cursor.as_ref().is_none_or(|previous| previous < &next));
        cursor = Some(next);
    }
}

#[tokio::test]
async fn refused_store_purge_replaces_pending_bytes_without_resettling() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Refused store").await;
        let entitlements = Arc::new(StoresRecorded::default());
        let state = fixture.state_with(Gates {
            entitlements: Some(entitlements.clone()),
            ..Default::default()
        });
        let (_, input, code, _) = SCAN_REFUSALS[0];
        let file = start_named(store, &state, &task, "release.env", input.len() as u64)
            .await
            .unwrap();
        put(store, &task, &file, 0, input.to_vec()).await.unwrap();
        assert_eq!(
            report(store, &state, &task, &file, input.len() as u64)
                .await
                .unwrap_err()
                .code(),
            code
        );
        let scope = Scope {
            kind: ScopeKind::Version,
            id: file.id.parse().unwrap(),
        };
        let row = fixture
            .database
            .query_one(
                &Query::select()
                    .column(Alias::new("storage_key"))
                    .from(Alias::new("space_agent_file_version"))
                    .and_where(Expr::col(Alias::new("id")).eq(scope.id))
                    .to_owned(),
            )
            .await
            .unwrap()
            .unwrap();
        let key = row.try_get_by_index::<String>(0).unwrap();
        erase_with_cause(store, scope, ErasureCause::Removal).await;
        purge_file_scope(store, &entitlements, &scope, ErasureCause::Removal).await;
        assert!(pending_bytes_delay(store, &key).await <= chrono::Duration::zero());
        assert_eq!(*entitlements.settled.lock().unwrap(), [(scope.id, None)]);
        assert!(entitlements.freed.lock().unwrap().is_empty());
        assert_eq!(
            read_started_agent_file(&state, &fixture.agent, &file.id)
                .await
                .unwrap_err()
                .code(),
            "agent_file.not_found"
        );
    })
    .await;
}

async fn pending_bytes_delay(store: &StoreFixture, key: &str) -> chrono::Duration {
    let row = store
        .fixture
        .database
        .query_one(
            &Query::select()
                .columns([Alias::new("due_at"), Alias::new("class")])
                .expr(Expr::current_timestamp())
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("location")).eq(key))
                .to_owned(),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.try_get_by_index::<String>(1).unwrap(), "hour");
    let due = row
        .try_get_by_index::<chrono::DateTime<chrono::Utc>>(0)
        .unwrap();
    let now = row
        .try_get_by_index::<chrono::DateTime<chrono::Utc>>(2)
        .unwrap();
    due - now
}

#[tokio::test]
async fn unpublished_text_is_due_within_erasure_window() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Interrupted text report").await;
        let state = fixture.state_with(Gates {
            entitlements: Some(Arc::new(StoresRecorded {
                fail_settle: true,
                ..Default::default()
            })),
            ..Default::default()
        });
        let text = b"Release notes";
        let file = start_named(store, &state, &task, "release.txt", text.len() as u64)
            .await
            .unwrap();
        put(store, &task, &file, 0, text.to_vec()).await.unwrap();
        let error = report(store, &state, &task, &file, text.len() as u64)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "server.internal");
        let scope = Scope {
            kind: ScopeKind::Version,
            id: file.id.parse().unwrap(),
        };
        erase_scope(store, scope).await;
        let locations = listing(store, &format!("lorebay/tenants/{TENANT_ID}/texts/")).await;
        assert_eq!(locations.len(), 1);
        assert!(pending_bytes_delay(store, &locations[0]).await <= chrono::Duration::minutes(30));
    })
    .await;
}

#[tokio::test]
async fn file_lists_page_and_count_only_visible_files() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let a = fixture.task("First task").await;
        let b = fixture.task("Second task").await;
        let visible = uploaded(store, &a, b"First file").await;
        super::helpers::wait_until_after(fixture.read(&a).await.files[0].completed_at).await;
        uploaded(store, &b, b"Second file").await;
        super::helpers::wait_until_after(fixture.read(&b).await.files[0].completed_at).await;
        let covered = uploaded_named(store, &a, "covered.bin", b"Third file").await;
        let scope = Scope {
            kind: ScopeKind::Version,
            id: covered.id.parse().unwrap(),
        };
        erase_scope(store, scope).await;
        let options = PageOptions::new(Some(1), None, PageSizes::default()).unwrap();
        let task_page = list_task_files(
            &fixture.state,
            &fixture.person,
            SPACE,
            a.task_id.expose(),
            options.clone(),
        )
        .await
        .unwrap();
        assert_eq!(task_page.items[0].file.id, visible.file_id);
        assert!(task_page.next_cursor.is_none());
        let page = list_space_files(
            &fixture.state,
            &fixture.person,
            SPACE,
            options,
            SpaceFileFilters::default(),
        )
        .await
        .unwrap();
        assert_eq!(page.items[0].task.key, b.key);
        assert!(page.next_cursor.is_some());
        let space = read_space(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap();
        assert_eq!(space.counts.files, 2);
    })
    .await;
}

#[tokio::test]
async fn put_agent_file_part_refuses_other_store() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Store address").await;
        let a = start(store, &fixture.state, &task, 4).await.unwrap();
        let b = start_named(store, &fixture.state, &task, "other.txt", 4)
            .await
            .unwrap();
        for (file, store_id) in [(&a.file_id, &b.id), (&b.key, &a.id)] {
            let at = FileAt { space: SPACE, file };
            let error = put_agent_file_part(
                &fixture.state,
                &store.streams,
                &fixture.agent,
                StorePart {
                    at: at.clone(),
                    store: store_id,
                    offset: 0,
                },
                body(b"file".to_vec()),
            )
            .await
            .unwrap_err();
            assert_eq!(error.code(), "agent_file.not_found");
            assert_eq!(
                report_agent_file(
                    &fixture.state,
                    &store.streams,
                    &fixture.agent,
                    StoreReport {
                        at: Some(at),
                        store: store_id,
                        sent: 4
                    }
                )
                .await
                .unwrap_err()
                .code(),
                "agent_file.not_found"
            );
        }
        assert!(listing(store, "lorebay/").await.is_empty());
        assert_eq!(
            put(store, &task, &a, 0, b"file".to_vec())
                .await
                .unwrap()
                .received,
            4
        );
        assert_eq!(
            report(store, &fixture.state, &task, &a, 4)
                .await
                .unwrap()
                .agent_file
                .size,
            Some(4)
        );
    })
    .await;
}

fn assert_delete_records(
    records: &Records,
    fixture: &Fixture,
    a: &AgentFileStore,
    files: &[AgentFileStore],
    tasks: [uuid::Uuid; 2],
) {
    let [first_task, task] = tasks;
    let records = records.lock().unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].len(), 1);
    assert_eq!(records[1].len(), files.len() + 1);
    for batch in records.iter() {
        for record in batch {
            assert_eq!(record.caller.as_ref(), Some(&fixture.person));
            assert_eq!(record.refs.len(), 1);
            assert!(
                matches!(&record.scope, lorebay_core::WriteScope::Tenant(tenant) if tenant == TENANT_ID)
            );
            assert!(record.refs[0].space_id.is_some());
        }
    }
    let first = &records[0][0];
    assert_eq!(first.operation, WriteOperation::DeleteAgentFile);
    assert_eq!(
        first.refs[0].record.as_ref().unwrap().id,
        a.file_id.parse::<uuid::Uuid>().unwrap()
    );
    assert_eq!(first.refs[0].outermost.as_ref().unwrap().kind, "task");
    assert_eq!(first.refs[0].outermost.as_ref().unwrap().id, first_task);
    assert_eq!(first.refs[0].record.as_ref().unwrap().kind, "file");
    let task_record = &records[1][0];
    assert_eq!(task_record.operation, WriteOperation::DeleteTask);
    assert_eq!(task_record.refs[0].record.as_ref().unwrap().id, task);
    assert_eq!(task_record.refs[0].record.as_ref().unwrap().kind, "task");
    for (record, file) in records[1][1..].iter().zip(files) {
        assert_eq!(record.refs[0].record.as_ref().unwrap().kind, "file");
        assert_eq!(record.operation, WriteOperation::DeleteTask);
        assert_eq!(
            record.refs[0].record.as_ref().unwrap().id,
            file.file_id.parse::<uuid::Uuid>().unwrap()
        );
        assert_eq!(record.refs[0].outermost.as_ref().unwrap().id, task);
    }
}

async fn assert_space_file_record(
    store_fixture: &StoreFixture,
    task: &CreatedTask,
    store: &AgentFileStore,
) -> anyhow::Result<()> {
    let fixture = &store_fixture.fixture;
    assert!(matches!(
        list_space_files(
            &fixture.state,
            &fixture.person,
            SPACE,
            PageOptions::new(None, None, PageSizes::default())?,
            SpaceFileFilters {
                name: Some("T-1/report\0.txt".to_owned()),
                ..SpaceFileFilters::default()
            },
        )
        .await,
        Err(AgentFileError::InvalidFilter("name"))
    ));
    let read = read_store_file(store_fixture, &fixture.state, &store.file_id).await?;
    let detail = live(read.detail);
    assert_eq!(detail.file.file.id, store.file_id);
    assert_eq!(
        detail.task.as_ref().map(|task| task.task_id.as_str()),
        Some(task.task_id.expose().as_str())
    );
    let page = list_space_files(
        &fixture.state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        SpaceFileFilters::default(),
    )
    .await?;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].files.len(), 1);
    assert_eq!(page.items[0].files[0].file.id, store.file_id);
    assert_eq!(page.items[0].task.key, task.key);
    let other = assert_file_read_policy(store_fixture, &store.file_id, &detail.space.id).await?;
    let state = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "list_files",
            space_id: Some(other.id),
        })),
        ..Gates::default()
    });
    let error = list_space_files(
        &state,
        &fixture.person,
        &other.slug,
        PageOptions::new(None, None, PageSizes::default())?,
        SpaceFileFilters::default(),
    )
    .await
    .err();
    let Some(AgentFileError::Caller(error)) = error else {
        anyhow::bail!("Expected the Host read refusal");
    };
    assert_read_refusal(error);
    Ok(())
}

async fn assert_file_read_policy(
    store: &StoreFixture,
    file_id: &str,
    space_id: &str,
) -> anyhow::Result<Space> {
    let fixture = &store.fixture;
    let other = create_space_as_owner(
        &fixture.state,
        &fixture.person,
        NewSpace::new("Other".into(), None)?,
    )
    .await?;
    for operation in ["list_files", "get_file"] {
        for refused_space in [space_id, &other.id] {
            let state = fixture.state_with(Gates {
                caller_policy: Some(Arc::new(RefuseRead {
                    operation,
                    space_id: Some(refused_space.to_owned()),
                })),
                ..Gates::default()
            });
            let result = if operation == "list_files" {
                list_space_files(
                    &state,
                    &fixture.person,
                    SPACE,
                    PageOptions::new(None, None, PageSizes::default())?,
                    SpaceFileFilters::default(),
                )
                .await
                .map(|page| page.items[0].files[0].file.id.clone())
            } else {
                read_store_file(store, &state, file_id)
                    .await
                    .map(|read| live(read.detail).file.file.id)
            };
            if refused_space == space_id {
                let Some(AgentFileError::Caller(error)) = result.err() else {
                    anyhow::bail!("Expected the Host read refusal");
                };
                assert_read_refusal(error);
            } else {
                assert_eq!(result?, file_id);
            }
        }
    }
    Ok(other)
}

async fn assert_scan_refusals(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    (records, entitlements): (&Records, &StoresRecorded),
) {
    let peer = store
        .fixture
        .agent_named(&store.fixture.person, "Other uploader")
        .await;
    for &(name, bytes, code, place) in SCAN_REFUSALS {
        let before = listing(store, "lorebay/").await;
        let file = start_named(store, state, task, name, bytes.len() as u64)
            .await
            .unwrap();
        put(store, task, &file, 0, bytes.to_vec()).await.unwrap();
        let error = report(store, state, task, &file, bytes.len() as u64)
            .await
            .unwrap_err();
        assert_eq!(error.code(), code);
        assert!(error.to_string().contains(place));
        assert!(!error.to_string().contains("secret12"));
        assert_eq!(listing(store, "lorebay/").await, before);
        assert!(
            store
                .fixture
                .read(task)
                .await
                .files
                .iter()
                .all(|f| f.id != file.file_id)
        );
        let replay = read_started_agent_file(state, &store.fixture.agent, &file.id)
            .await
            .unwrap_err();
        assert_eq!(replay.code(), code);
        assert_eq!(replay.to_string(), error.to_string());
        for (caller, expected) in [(&store.fixture.agent, code), (&peer, "file.store_ended")] {
            let repeat = StoreReport {
                at: None,
                store: &file.id,
                sent: bytes.len() as u64,
            };
            let replay = report_agent_file(state, &store.streams, caller, repeat)
                .await
                .unwrap_err();
            assert_eq!(replay.code(), expected);
            if caller.agent_id() == store.fixture.agent.agent_id() {
                assert_eq!(replay.to_string(), error.to_string());
            }
        }
    }
    assert_scan_settlements(records, entitlements);
}

async fn assert_scanned_versions(store: &StoreFixture, task: &CreatedTask) {
    let long_text = format!("<!--h-->{}", "x".repeat(1_200_000));
    let texts_prefix = format!("lorebay/tenants/{TENANT_ID}/texts/");
    let before_texts = listing(store, &texts_prefix).await.len();
    let notes = upload_and_assert_scanned(
        store,
        task,
        "notes.txt",
        "Hello<!--x-->\u{200B} world".as_bytes(),
        ("Hello world", 2, None),
    )
    .await;
    assert_historical_unscanned(store, task, &notes).await;
    upload_and_assert_scanned(
        store,
        task,
        "clean.pdf",
        include_bytes!("../fixtures/clean.pdf").as_slice(),
        ("Hello\n\nWorld\n", 0, None),
    )
    .await;
    upload_and_assert_scanned(
        store,
        task,
        "image.pdf",
        include_bytes!("../fixtures/empty.pdf").as_slice(),
        ("", 0, None),
    )
    .await;
    let expected_long = "x".repeat(1_000_000);
    upload_and_assert_scanned(
        store,
        task,
        "long.txt",
        long_text.as_bytes(),
        (&expected_long, 1, Some("first 1 MB of 1.2 MB")),
    )
    .await;
    assert_eq!(listing(store, &texts_prefix).await.len(), before_texts + 4);
}

async fn upload_and_assert_scanned(
    store: &StoreFixture,
    task: &CreatedTask,
    name: &str,
    bytes: &[u8],
    (expected_text, expected_runs, expected_cut): (&str, u64, Option<&str>),
) -> String {
    let fixture = &store.fixture;
    let file = start_named(store, &fixture.state, task, name, bytes.len() as u64)
        .await
        .unwrap();
    put(store, task, &file, 0, bytes.to_vec()).await.unwrap();
    let saved = report(store, &fixture.state, task, &file, bytes.len() as u64)
        .await
        .unwrap();
    assert_eq!(saved.agent_file.scanned, Some(true));
    assert_version_hash(&saved.agent_file, bytes);
    assert_eq!(
        live(
            read_store_file(store, &fixture.state, &file.file_id)
                .await
                .unwrap()
                .detail
        )
        .file
        .file
        .scanned,
        Some(true)
    );
    let read = read_agent_file(
        &fixture.state,
        &store.streams,
        &fixture.person,
        &file.file_id,
        None,
    )
    .await
    .unwrap();
    let text = live(read.detail).file.file.text.unwrap();
    if !expected_text.is_empty() || name == "image.pdf" {
        assert_eq!(text, expected_text);
    }
    assert_eq!(read.hidden_runs, Some(expected_runs));
    assert_eq!(read.text_cut.as_deref(), expected_cut);
    file.file_id
}

async fn assert_historical_unscanned(store: &StoreFixture, task: &CreatedTask, file_id: &str) {
    let fixture = &store.fixture;
    // A historical version was never scanned; no live API can create that state.
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_agent_file_version"))
                .value(Alias::new("scanned"), false)
                .value(Alias::new("text_storage_key"), Option::<String>::None)
                .value(Alias::new("text_size"), Option::<i64>::None)
                .value(Alias::new("hidden_runs"), Option::<i64>::None)
                .and_where(
                    Expr::col(Alias::new("file_id")).eq(file_id.parse::<uuid::Uuid>().unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(
        live(
            read_store_file(store, &fixture.state, file_id)
                .await
                .unwrap()
                .detail
        )
        .file
        .file
        .scanned,
        Some(false)
    );
    let unscanned = read_agent_file(
        &fixture.state,
        &store.streams,
        &fixture.person,
        file_id,
        None,
    )
    .await
    .unwrap();
    let detail = live(unscanned.detail);
    assert_eq!(detail.file.file.scanned, Some(false));
    assert_eq!(detail.file.file.text, None);
    assert_eq!(unscanned.hidden_runs, None);
    assert_eq!(unscanned.text_cut, None);
    assert_eq!(
        fixture
            .read(task)
            .await
            .files
            .iter()
            .find(|f| f.id == file_id)
            .unwrap()
            .scanned,
        Some(false)
    );
}

fn assert_scan_settlements(records: &Records, entitlements: &StoresRecorded) {
    assert_eq!(entitlements.settled.lock().unwrap().len(), 4);
    assert!(
        entitlements
            .settled
            .lock()
            .unwrap()
            .iter()
            .all(|(_, size)| size.is_none())
    );
    assert_eq!(
        records
            .lock()
            .unwrap()
            .iter()
            .flatten()
            .filter(|r| r.operation == WriteOperation::RefuseAgentFile)
            .count(),
        4
    );
    entitlements.settled.lock().unwrap().clear();
    records.lock().unwrap().clear();
    entitlements.checked.lock().unwrap().clear();
}

#[tokio::test]
async fn read_task_returns_all_completed_files_in_order() {
    with_sqlite(async |fixture, _| assert_completed_file_order(fixture).await).await;
    with_postgres(assert_completed_file_order).await;
}

async fn assert_completed_file_order(fixture: &Fixture) {
    // One more completed file than the repository's lookup batch size.
    const FILE_COUNT: usize = 501;
    fixture.space().await;
    let task = fixture.task("Task with many completed files").await;
    let rate_clock = Arc::new(StepClock::at(SystemTime::now()));
    let state = fixture.state_with(Gates {
        rate_limits: Some(Arc::new(MemoryRateLimitStore::new(rate_clock.clone()))),
        ..Gates::default()
    });
    let mut expected = Vec::with_capacity(FILE_COUNT);
    for number in 1..=FILE_COUNT {
        let input = NewAgentFileLink::builder()
            .address(LinkAddress::try_from(format!("https://example.com/files/{number}")).unwrap())
            .build();
        let linked = state
            .run_write(async |write| {
                link_agent_file(write, &fixture.agent, target(&task), input).await
            })
            .await
            .unwrap();
        expected.push((linked.file.id, Some("research".to_owned())));
        rate_clock.advance(AGENT_WRITE_WINDOW.as_secs());
    }

    let files = fixture.read(&task).await.files;
    let actual: Vec<_> = files
        .into_iter()
        .map(|file| (file.id, file.agent_name))
        .collect();
    assert_eq!(actual, expected);
}

#[tokio::test]
async fn link_agent_file_records_updates_reads_and_purges() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("External links").await;
        let entitlements = Arc::new(StoresRecorded {
            refuse_stores: true,
            ..Default::default()
        });
        let records = Records::default();
        let state = fixture.state_on(
            &fixture.database,
            Gates {
                records: Some(records.clone()),
                entitlements: Some(entitlements.clone()),
                ..Default::default()
            },
        );
        let stored_err = start(store, &state, &task, 4).await.unwrap_err();
        assert_eq!(stored_err.code(), "store.limit_reached");
        assert_eq!(FILE_LINKED.name, "file.linked");
        assert_eq!(
            authorize_repeat(
                &state,
                &fixture.person,
                WriteOperation::LinkFile,
                CallTarget::Object(TargetKind::Task, task.task_id.expose()),
            )
            .await
            .unwrap_err()
            .code(),
            "task.agent_only"
        );
        assert_link_address_refusals();
        let replaced = assert_link_record_and_replace(&state, fixture, &task).await;
        assert_link_core_reads(store, &state, fixture, &task, &replaced.file).await;
        assert_eq!(
            records
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .filter(|r| r.operation == WriteOperation::LinkFile)
                .count(),
            2
        );
        assert_covered_link_update_refused(store, &state, &task, &replaced.file.id).await;
        assert_link_deletes_and_purge(store, &state, fixture, &task, &replaced.file).await;
    })
    .await;
}

async fn assert_covered_link_update_refused(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    file_id: &str,
) {
    erase_scope(
        store,
        Scope {
            kind: ScopeKind::File,
            id: file_id.parse().unwrap(),
        },
    )
    .await;
    let fixture = &store.fixture;
    let input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/pr/42".to_owned()).unwrap())
        .build();
    let error = state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(task), input).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "file.version_deleted");
}

fn assert_link_address_refusals() {
    for bad in [
        "javascript:alert(1)",
        " https://example.com/trimmed",
        "https://user:secret12@example.com/p",
    ] {
        assert!(matches!(
            LinkAddress::try_from(bad.to_owned()),
            Err(AgentFileTextError::NotHttpAddress | AgentFileTextError::AddressContainsSecret)
        ));
    }
}

async fn assert_link_record_and_replace(
    state: &LibraryState,
    fixture: &Fixture,
    task: &CreatedTask,
) -> lorebay_core::AgentFileLinkOutcome {
    let first = record_initial_link(state, fixture, task).await;
    let replace_input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/pr/42".to_owned()).unwrap())
        .build();
    let replaced = state
        .run_write(async |write| {
            link_agent_file(write, &fixture.agent, target(task), replace_input).await
        })
        .await
        .unwrap();
    assert!(!replaced.created);
    assert_eq!(replaced.file.id, first.file.id);
    assert_eq!(replaced.file.key, first.file.key);
    assert_eq!(replaced.file.created_at, first.file.created_at);
    assert_eq!(
        replaced.omitted,
        vec![
            "source",
            "source_kind",
            "title",
            "summary",
            "role",
            "version",
            "status",
            "status_at",
            "audience",
        ]
    );
    assert!(replaced.version_prompt.is_some());
    assert_eq!(replaced.file.link.as_ref().unwrap().title, None);
    assert_eq!(replaced.file.link.as_ref().unwrap().audience, None);
    replaced
}

async fn record_initial_link(
    state: &LibraryState,
    fixture: &Fixture,
    task: &CreatedTask,
) -> lorebay_core::AgentFileLinkOutcome {
    let first_input = NewAgentFileLink::builder()
        .address(LinkAddress::try_from("https://example.com/pr/42".to_owned()).unwrap())
        .source(Some(LinkText::try_from("GitHub".to_owned()).unwrap()))
        .source_kind(Some(LinkText::try_from("pull_request".to_owned()).unwrap()))
        .title(Some(LinkText::try_from("Initial PR".to_owned()).unwrap()))
        .summary(Some(
            AgentFileSummary::try_from("First pass".to_owned()).unwrap(),
        ))
        .role(Some(LinkRole::Produced))
        .version(Some(LinkText::try_from("abc1234".to_owned()).unwrap()))
        .status(Some(LinkText::try_from("open".to_owned()).unwrap()))
        .status_at(Some(parse_link_status_at("2026-12-16T12:00:00Z").unwrap()))
        .audience(Some(LinkAudience::people(vec!["Sam".to_owned()]).unwrap()))
        .build();
    let first = state
        .run_write(async |write| {
            link_agent_file(write, &fixture.agent, target(task), first_input).await
        })
        .await
        .unwrap();
    assert!(first.created);
    assert!(first.omitted.is_empty());
    assert_eq!(first.version_prompt, None);
    let link = first.file.link.as_ref().unwrap();
    assert_eq!(link.recorded_for_name, "alice");
    assert_eq!(first.file.agent_name.as_deref(), Some("research"));
    let task_after = read_task(state, &fixture.person, SPACE, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(task_after.task.last_activity_at >= first.file.completed_at);
    first
}

async fn assert_link_core_reads(
    store: &StoreFixture,
    state: &LibraryState,
    fixture: &Fixture,
    task: &CreatedTask,
    file: &lorebay_core::AgentFile,
) {
    let replayed = read_linked_agent_file(state, &fixture.person, &file.id)
        .await
        .unwrap();
    assert_eq!(replayed.file.id, file.id);
    let space_page = list_space_files(
        state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
        SpaceFileFilters::default(),
    )
    .await
    .unwrap();
    assert_eq!(space_page.items.len(), 1);
    assert_eq!(space_page.items[0].files.len(), 1);
    assert_eq!(space_page.items[0].files[0].kind, "link");
    assert_eq!(space_page.items[0].files[0].file.version, None);
    let task_page = list_task_files(
        state,
        &fixture.person,
        SPACE,
        task.task_id.expose(),
        PageOptions::new(None, None, PageSizes::default()).unwrap(),
    )
    .await
    .unwrap();
    assert_eq!(task_page.items.len(), 1);
    assert_eq!(task_page.items[0].file.id, file.id);
    let detail = live(
        read_store_file(store, state, &file.key)
            .await
            .unwrap()
            .detail,
    );
    assert_eq!(detail.file.kind, "link");
    assert_link_agent_read_and_refusals(store, state, fixture, file).await;
}

async fn assert_link_agent_read_and_refusals(
    store: &StoreFixture,
    state: &LibraryState,
    fixture: &Fixture,
    file: &lorebay_core::AgentFile,
) {
    let agent_read = read_agent_file(state, &store.streams, &fixture.person, &file.id, None)
        .await
        .unwrap();
    assert_eq!(agent_read.download, None);
    assert_eq!(live(agent_read.detail).file.file.version, None);
    assert_eq!(
        read_agent_file(state, &store.streams, &fixture.person, &file.id, Some(1))
            .await
            .unwrap_err()
            .code(),
        "agent_file.not_found"
    );
    assert_eq!(
        read_agent_file_content(
            state,
            &store.streams,
            &fixture.person,
            lorebay_core::FileContentRead {
                space: SPACE,
                key: &file.key,
                range: None,
                version: None,
            },
        )
        .await
        .unwrap_err()
        .code(),
        "agent_file.not_found"
    );
}

async fn assert_link_deletes_and_purge(
    store: &StoreFixture,
    state: &LibraryState,
    fixture: &Fixture,
    task: &CreatedTask,
    file: &lorebay_core::AgentFile,
) {
    state
        .run_write(async |write| {
            delete_agent_file(write, &fixture.person, target(task), &file.key).await
        })
        .await
        .unwrap();
    let second = state
        .run_write(async |write| {
            link_agent_file(
                write,
                &fixture.agent,
                target(task),
                NewAgentFileLink::builder()
                    .address(LinkAddress::try_from("https://example.com/doc/2".to_owned()).unwrap())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| delete_task(write, &fixture.person, target(task)).await)
        .await
        .unwrap();
    assert_eq!(
        read_store_file(store, state, &second.file.key)
            .await
            .unwrap_err()
            .code(),
        "agent_file.not_found"
    );
    let third_task = fixture.task("Tenant purge link").await;
    state
        .run_write(async |write| {
            link_agent_file(
                write,
                &fixture.agent,
                target(&third_task),
                NewAgentFileLink::builder()
                    .address(LinkAddress::try_from("https://example.com/doc/3".to_owned()).unwrap())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| {
            delete_tenant(write, None, TENANT_ID, TenantKind::Org, &registry()).await
        })
        .await
        .unwrap();
    purge_prefix_and_wait(store, &format!("lorebay/tenants/{TENANT_ID}/")).await;
}

async fn store_supporting_file(
    fixture: &Fixture,
    streams: &FileStreams,
    task: &CreatedTask,
    name: &str,
    contents: &[u8],
) -> AgentFileStore {
    let file = NewAgentFile::builder()
        .file_name(AgentFileName::try_from(name.to_owned()).unwrap())
        .summary(AgentFileSummary::try_from("Supporting file".to_owned()).unwrap())
        .role(AgentFileRole::Supporting)
        .build();
    let started = fixture
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                streams,
                &fixture.agent,
                target(task),
                NewAgentFileStore {
                    file,
                    size: contents.len() as u64,
                },
            )
            .await
        })
        .await
        .unwrap();
    put_agent_file_part(
        &fixture.state,
        streams,
        &fixture.agent,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &started.file_id,
            },
            store: &started.id,
            offset: 0,
        },
        body(contents.to_vec()),
    )
    .await
    .unwrap();
    report_agent_file(
        &fixture.state,
        streams,
        &fixture.agent,
        StoreReport {
            at: Some(FileAt {
                space: SPACE,
                file: &started.file_id,
            }),
            store: &started.id,
            sent: contents.len() as u64,
        },
    )
    .await
    .unwrap();
    started
}

async fn finish_and_delete_keys(
    fixture: &Fixture,
    task: &CreatedTask,
    keys: &[&str],
) -> Vec<ResultDeliverable> {
    finish_with_deliverables(fixture, task).await;
    delete_files_with_threads(fixture, task, keys).await;
    fixture.read(task).await.task.result.unwrap().deliverables
}

pub(super) async fn finish_with_deliverables(fixture: &Fixture, task: &CreatedTask) {
    let finish = TaskFinishInput::builder()
        .result(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Files ready for review".to_owned()))
                    .build(),
            )
            .unwrap(),
        )
        .ending(TaskEnding::Done)
        .build();
    fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), finish).await)
        .await
        .unwrap();
}

async fn delete_files_with_threads(fixture: &Fixture, task: &CreatedTask, keys: &[&str]) {
    let result = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::Result(&task.key),
    };
    let files: Vec<_> = keys
        .iter()
        .map(|key| CommentTarget {
            space: SPACE,
            record: CommentRecordRef::File(key),
        })
        .collect();
    for thread in once(&result).chain(&files) {
        assert_eq!(add_test_comment(fixture, *thread).await.number, 1);
    }
    for (index, key) in keys.iter().enumerate() {
        fixture
            .state
            .run_write(async |write| {
                delete_agent_file(write, &fixture.person, target(task), key).await
            })
            .await
            .unwrap();
        let error = list_comments(&fixture.state, &fixture.person, files[index], page())
            .await
            .unwrap_err();
        assert!(matches!(error, CommentError::NotFound));
        assert_eq!(test_comment_count(fixture, result).await, 1);
        for sibling in &files[index + 1..] {
            assert_eq!(test_comment_count(fixture, *sibling).await, 1);
            assert_eq!(add_test_comment(fixture, *sibling).await.number, 2);
        }
    }
}

#[tokio::test]
async fn deleted_deliverable_tombstones_preserve_name_and_role() {
    with_sqlite(async |fixture, _| {
        fixture.space().await;
        let task = fixture.task("Supporting and link tombstones").await;
        let supporting_key = store_supporting_file(
            fixture,
            &fixture.streams,
            &task,
            "partner-rollout-matrix.csv",
            b"region,status\nnorth,ready\n",
        )
        .await
        .key;
        let linked = fixture
            .state
            .run_write(async |write| {
                link_agent_file(
                    write,
                    &fixture.agent,
                    target(&task),
                    NewAgentFileLink::builder()
                        .address(
                            LinkAddress::try_from("https://example.com/spec".to_owned()).unwrap(),
                        )
                        .title(Some(LinkText::try_from("Rollout spec".to_owned()).unwrap()))
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        let deliverables =
            finish_and_delete_keys(fixture, &task, &[&supporting_key, &linked.file.key]).await;
        assert_eq!(deliverables.len(), 2);
        assert!(matches!(
            &deliverables[0],
            ResultDeliverable::Tombstone(tombstone)
                if tombstone.key == supporting_key
                    && tombstone.name == "partner-rollout-matrix.csv"
                    && tombstone.role == TombstoneDeliverableRole::Supporting
                    && tombstone.tombstone.starts_with("v1 deleted by ")
                    && tombstone.tombstone_code == "file_gone.deleted"
                    && tombstone.tombstone_values.get("by").and_then(Value::as_str)
                        == Some("alice")
        ));
        assert!(matches!(
            &deliverables[1],
            ResultDeliverable::Tombstone(tombstone)
                if tombstone.key == linked.file.key
                    && tombstone.name == "Rollout spec"
                    && tombstone.role == TombstoneDeliverableRole::Link
                    && tombstone.tombstone.starts_with("deleted by ")
                    && tombstone.tombstone_code == "file_gone.deleted"
                    && tombstone.tombstone_values.get("by").and_then(Value::as_str)
                        == Some("alice")
                    && !tombstone.tombstone_values.contains_key("version")
        ));
    })
    .await;
}

#[tokio::test]
async fn deleted_deliverable_names_version_and_current_person() {
    with_sqlite(async |fixture, _| assert_deleted_deliverable_after_rename(fixture).await).await;
    with_postgres(assert_deleted_deliverable_after_rename).await;
}

async fn assert_deleted_deliverable_after_rename(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Renamed deleter tombstone").await;
    let file_key = store_supporting_file(fixture, &fixture.streams, &task, "notes.txt", b"hello\n")
        .await
        .key;
    let _ = finish_and_delete_keys(fixture, &task, &[&file_key]).await;
    let details = PersonDetails::new("alice".into(), "Dana Chen".into()).unwrap();
    fixture
        .state
        .run_write(async |write| {
            change_person(
                write,
                &fixture.person.tenant_id,
                fixture.person.person_id(),
                details,
            )
            .await
        })
        .await
        .unwrap();
    assert_renamed_deliverable_tombstone(fixture, &task.key).await;
}

async fn assert_renamed_deliverable_tombstone(fixture: &Fixture, task_key: &str) {
    let read = read_task(&fixture.state, &fixture.person, SPACE, task_key, None)
        .await
        .unwrap();
    let deliverables = &read.task.result.as_ref().unwrap().deliverables;
    assert_eq!(deliverables.len(), 1);
    let tombstone = match &deliverables[0] {
        ResultDeliverable::Tombstone(tombstone) => Some(tombstone),
        ResultDeliverable::File(_) => None,
    }
    .unwrap();
    let at = DateTime::parse_from_rfc3339(tombstone.tombstone_values["at"].as_str().unwrap())
        .unwrap()
        .with_timezone(&Utc);
    let expected = format!("v1 deleted by Dana Chen · {}", at.format("%b %-d, %Y"));
    assert_eq!(tombstone.tombstone, expected);
    assert!(!tombstone.tombstone.contains("alice"));
    assert_eq!(tombstone.tombstone_code, "file_gone.deleted");
    assert_eq!(
        tombstone.tombstone_values.get("by").and_then(Value::as_str),
        Some("Dana Chen")
    );
    assert_eq!(
        tombstone
            .tombstone_values
            .get("by_id")
            .and_then(Value::as_str),
        Some(fixture.person.person_id())
    );
    assert_eq!(
        tombstone
            .tombstone_values
            .get("version")
            .and_then(Value::as_u64),
        Some(1)
    );
}

#[tokio::test]
async fn owner_delete_preserves_erased_version_without_actor() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Erased then deleted").await;
        let file =
            store_supporting_file(fixture, &store.streams, &task, "secret.txt", b"data\n").await;
        finish_with_deliverables(fixture, &task).await;
        let scope = Scope {
            kind: ScopeKind::Version,
            id: file.id.parse().unwrap(),
        };
        erase_with_cause(store, scope, ErasureCause::Erasure).await;
        fixture
            .state
            .run_write(async |write| {
                delete_agent_file(write, &fixture.person, target(&task), &file.key).await
            })
            .await
            .unwrap();
        let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
            .await
            .unwrap();
        let ResultDeliverable::Tombstone(tombstone) =
            &read.task.result.as_ref().unwrap().deliverables[0]
        else {
            panic!("expected tombstone deliverable");
        };
        assert_eq!(tombstone.tombstone_code, "file_gone.erased");
        assert_eq!(tombstone.name, "File");
        assert_eq!(tombstone.tombstone_values["version"], 1);
        assert!(tombstone.tombstone_values.get("by").is_none());
        assert!(tombstone.tombstone_values.get("by_id").is_none());
        assert!(!tombstone.tombstone.contains("alice"));
        assert!(!tombstone.tombstone.contains("secret.txt"));
    })
    .await;
}

#[tokio::test]
async fn archived_space_stops_reports_and_deleted_space_releases_abandoned_stores() {
    with_blob_stores(async |store| archived_store(store).await).await;
}

async fn archived_store(store: &StoreFixture) {
    let fixture = &store.fixture;
    fixture.space().await;
    let (admin, _) = super::helpers::org_member(
        &fixture.state,
        &Default::default(),
        &fixture.person,
        "operator",
        &[SPACE],
    )
    .await;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "operator",
        lorebay_core::SpaceRole::Admin,
    )
    .await
    .unwrap();
    let task = fixture.task("Upload notes").await;
    let entitlements = Arc::new(StoresRecorded::default());
    let state = fixture.state_with(Gates {
        entitlements: Some(entitlements.clone()),
        ..Default::default()
    });
    let published = uploaded_named(store, &task, "reading.txt", b"Keep this accessible").await;
    let text = b"These notes can be read.";
    let file = start_named(store, &state, &task, "notes.txt", text.len() as u64)
        .await
        .unwrap();
    put(store, &task, &file, 0, text.to_vec()).await.unwrap();
    held_file_checks(store, &state, (&task, &file, text), &admin).await;
    let before = listing(store, &format!("lorebay/tenants/{TENANT_ID}/texts/")).await;
    store_state_during_scan(store, &state, &file, None).await;
    assert_eq!(
        listing(store, &format!("lorebay/tenants/{TENANT_ID}/texts/")).await,
        before
    );
    assert_eq!(fixture.read(&task).await.files.len(), 1);
    assert_archive_file_removal(store, &admin, &task, &published).await;
    hold_for_review(&state, TENANT_ID, lorebay_core::SpaceHoldScope::Tenant)
        .await
        .unwrap();
    lorebay_core::delete_space(&fixture.state, &fixture.person, SPACE, true, Some("Team"))
        .await
        .unwrap();
    expire_store(store, &state, &file, &entitlements).await;
}

async fn held_file_checks(
    store: &StoreFixture,
    state: &LibraryState,
    (task, file, text): (&CreatedTask, &AgentFileStore, &[u8]),
    admin: &Caller,
) {
    let owner_copy = uploaded_named(store, task, "owner.txt", b"Finished notes").await;
    let (contributor, writer_task, key) = contributor_file(&store.fixture).await;
    let before = listing(store, &format!("lorebay/tenants/{TENANT_ID}/texts/")).await;
    let unsent = start_named(store, state, task, "unsent.txt", text.len() as u64)
        .await
        .unwrap();
    let (streams, counter) = store_state_during_scan(store, state, file, Some(review_hold())).await;
    counter.calls.store(0, Ordering::SeqCst);
    let held = put_agent_file_part(
        state,
        &streams,
        &store.fixture.agent,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &unsent.file_id,
            },
            store: &unsent.id,
            offset: 0,
        },
        body(text.to_vec()),
    )
    .await
    .unwrap_err();
    assert_eq!(held.code(), "space.held");
    assert_eq!(counter.calls.load(Ordering::SeqCst), 0);
    assert_eq!(
        listing(store, &format!("lorebay/tenants/{TENANT_ID}/texts/")).await,
        before
    );
    let refused = super::helpers::delete(state, &contributor, target(&writer_task), &key)
        .await
        .unwrap_err();
    assert_eq!(refused.code(), "space.held");
    for (lead, task, key) in [
        (admin, &writer_task, key),
        (&store.fixture.person, task, owner_copy.key),
    ] {
        super::helpers::delete(state, lead, target(task), &key)
            .await
            .unwrap();
    }
    lorebay_core::change_space_hold(state, TENANT_ID, lorebay_core::SpaceHoldScope::Tenant, None)
        .await
        .unwrap();
}

async fn contributor_file(fixture: &Fixture) -> (Caller, CreatedTask, String) {
    let (contributor, _) = super::helpers::org_member(
        &fixture.state,
        &Default::default(),
        &fixture.person,
        "writer",
        &[SPACE],
    )
    .await;
    let writer = fixture.agent_named(&contributor, "Reviewer").await;
    let writer_task = new_task(&fixture.state, &writer, "Supporting references").await;
    let link = fixture
        .state
        .run_write(async |write| {
            link_agent_file(
                write,
                &writer,
                target(&writer_task),
                NewAgentFileLink::builder()
                    .address(LinkAddress::try_from("https://example.com/guide".to_owned()).unwrap())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    (contributor, writer_task, link.file.key)
}

async fn store_state_during_scan(
    store: &StoreFixture,
    state: &LibraryState,
    file: &AgentFileStore,
    hold: Option<lorebay_core::SpaceHoldInput>,
) -> (FileStreams, Arc<LostPart>) {
    use super::helpers::Pause;
    use lorebay_core::archive_space;
    let fixture = &store.fixture;
    let pause = Pause::default();
    let counter = Arc::new(LostPart {
        inner: store.blobs.clone(),
        fail: AtomicBool::new(false),
        calls: AtomicUsize::new(0),
        aborts: AtomicUsize::new(0),
        erase_on_create: None,
        before_read: Some(pause.gate()),
    });
    let streams = FileStreams::new(
        counter.clone(),
        store.streams.keys.clone(),
        store.streams.root.clone(),
    );
    let report = report_agent_file(
        state,
        &streams,
        &fixture.agent,
        StoreReport {
            at: Some(FileAt {
                space: SPACE,
                file: &file.file_id,
            }),
            store: &file.id,
            sent: file.declared_size,
        },
    );
    let code = if hold.is_some() {
        "space.held"
    } else {
        "space.archived"
    };
    let change = async {
        pause.reached().await;
        if hold.is_some() {
            lorebay_core::change_space_hold(
                state,
                TENANT_ID,
                lorebay_core::SpaceHoldScope::Tenant,
                hold,
            )
            .await
            .unwrap();
        } else {
            archive_space(state, &fixture.person, SPACE, true)
                .await
                .unwrap();
        }
        pause.release();
    };
    let (result, ()) = tokio::join!(report, change);
    assert_eq!(result.unwrap_err().code(), code);
    (streams, counter)
}

async fn expire_store(
    store: &StoreFixture,
    state: &LibraryState,
    file: &AgentFileStore,
    entitlements: &StoresRecorded,
) {
    use lorebay_core::EndAbandonedStoresJob;
    assert!(entitlements.settled.lock().unwrap().is_empty());
    let clock = Arc::new(FixedClock(
        SystemTime::UNIX_EPOCH + Duration::from_millis(file.expires_at as u64 + 1),
    ));
    let runner = run_jobs(
        store,
        state,
        vec![Arc::new(EndAbandonedStoresJob::new(clock))],
    )
    .await;
    timeout(Duration::from_secs(20), async {
        while entitlements.settled.lock().unwrap().is_empty() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    runner.stop().await;
    assert_eq!(
        *entitlements.settled.lock().unwrap(),
        [(file.id.parse().unwrap(), None)]
    );
}

async fn assert_archive_file_removal(
    store: &StoreFixture,
    admin: &Caller,
    task: &CreatedTask,
    file: &AgentFileStore,
) {
    use lorebay_core::{CommentCall, NewComment, add_comment, prepare_comment_call};

    let fixture = &store.fixture;
    let (state, owner) = (&fixture.state, &fixture.person);
    assert_eq!(
        live(
            read_space_file(
                state,
                &store.streams,
                owner,
                FileAt {
                    space: SPACE,
                    file: &file.key
                },
                None
            )
            .await
            .unwrap()
            .detail
        )
        .space
        .state,
        "archived"
    );
    let thread = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::File(&file.key),
    };
    let ids = prepare_comment_call(
        state,
        owner,
        CommentCall {
            target: thread,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    let input = NewComment::builder()
        .body("Review the uploaded notes.")
        .build();
    let comment_error = state
        .run_write(async |write| add_comment(write, owner, thread, input, &ids).await)
        .await
        .unwrap_err();
    assert_eq!(comment_error.problem().unwrap().code.code, "space.archived");
    let denied = state
        .run_write(async |write| delete_agent_file(write, admin, target(task), &file.key).await)
        .await
        .unwrap_err();
    assert_eq!(denied.code(), "space.archived");
    state
        .run_write(async |write| delete_agent_file(write, owner, target(task), &file.key).await)
        .await
        .unwrap();
    assert!(fixture.read(task).await.files.is_empty());
}

#[tokio::test]
async fn tenant_storage_totals_match_space_split_by_person_and_agent() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let space = read_space(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap();
        let other = super::isolation::other_tenant(fixture).await;
        let second = fixture.agent_named(&fixture.person, "Second agent").await;
        let task = fixture.task("First agent's file").await;
        uploaded(store, &task, &[b'a'; 40]).await;
        let task = new_task(&fixture.state, &second, "Second agent's files").await;
        let uploader = (&second, SPACE);
        let second_file = uploaded_as(store, uploader, &task, "report.bin", &[b'x'; 60]).await;
        uploaded_as(store, uploader, &task, "report.bin", b"").await;
        let side = create_space_as_owner(
            &fixture.state,
            &fixture.person,
            NewSpace::new("Side room".into(), None).unwrap(),
        )
        .await
        .unwrap();
        fixture.join_agent(&fixture.agent, &side.id).await;
        let tx = fixture.database.begin().await.unwrap();
        assert_eq!(
            space_storage_in(&tx, TENANT_ID, &side.id).await.unwrap(),
            StorageTotals::default()
        );
        let totals = space_storage_in(&tx, TENANT_ID, &space.id).await.unwrap();
        assert_split(
            &totals,
            &fixture.person,
            &[(&fixture.agent, 40), (&second, 60)],
        );
        for (tenant, id) in [
            (other.tenant_id.as_str(), space.id.as_str()),
            (TENANT_ID, "unknown"),
        ] {
            assert_missing(space_storage_in(&tx, tenant, id).await.unwrap_err());
        }
        tx.commit().await.unwrap();
        let task = new_task_in_space(&fixture.state, &fixture.agent, &side.id, "Other files").await;
        uploaded_as(
            store,
            (&fixture.agent, &side.id),
            &task,
            "report.bin",
            &[b'x'; 20],
        )
        .await;
        assert_storage_after_departure(store, &space, &side, &second, &second_file).await;
    })
    .await;
}

async fn assert_storage_after_departure(
    store: &StoreFixture,
    space: &Space,
    side: &Space,
    second: &Caller,
    second_file: &AgentFileStore,
) {
    let fixture = &store.fixture;
    let (state, person) = (&fixture.state, &fixture.person);
    let task = fixture.task("Uncommitted stores").await;
    start_named(store, state, &task, "pending.bin", 15)
        .await
        .unwrap();
    refused_for_scan(store, state, &task).await;
    let agent = second.agent().unwrap();
    remove_agent(state, person, SPACE, agent, true)
        .await
        .unwrap();
    archive_space(state, person, &space.id, true).await.unwrap();
    let hold = SpaceHoldScope::Space(side.id.parse().unwrap());
    hold_for_review(state, TENANT_ID, hold).await.unwrap();
    let scope = version_scope(second_file);
    erase_with_cause(store, scope, ErasureCause::Removal).await;
    let tx = fixture.database.begin().await.unwrap();
    let totals = tenant_storage_in(&tx, TENANT_ID).await.unwrap().totals;
    assert_split(&totals, person, &[(&fixture.agent, 60), (second, 60)]);
    tx.commit().await.unwrap();
    purge_file_scope(
        store,
        &Arc::new(StoresRecorded::default()),
        &scope,
        ErasureCause::Removal,
    )
    .await;
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == FILE_BYTES_FREED.name
    })
    .await
    .unwrap();
    assert_storage_scope_deletion(fixture, space, side).await;
}

async fn assert_storage_scope_deletion(fixture: &Fixture, space: &Space, side: &Space) {
    let tx = fixture.database.begin().await.unwrap();
    let totals = tenant_storage_in(&tx, TENANT_ID).await.unwrap().totals;
    assert_split(&totals, &fixture.person, &[(&fixture.agent, 60)]);
    let deletion = ErasureCause::Deletion;
    let scope = storage_scope(ScopeKind::Space, &space.id);
    erase_storage_scope(&tx, scope, TENANT_ID, deletion).await;
    let result = space_storage_in(&tx, TENANT_ID, &space.id).await;
    assert_missing(result.unwrap_err());
    let totals = tenant_storage_in(&tx, TENANT_ID).await.unwrap().totals;
    assert_eq!(totals.held_bytes, 20);
    let scope = storage_scope(ScopeKind::Tenant, TENANT_ID);
    erase_storage_scope(&tx, scope, TENANT_ID, deletion).await;
    let result = space_storage_in(&tx, TENANT_ID, &side.id).await;
    assert_missing(result.unwrap_err());
    assert_missing(tenant_storage_in(&tx, TENANT_ID).await.unwrap_err());
    tx.rollback().await.unwrap();
}

fn assert_split(totals: &StorageTotals, person: &Caller, expected: &[(&Caller, u64)]) {
    let held_bytes = expected.iter().map(|(_, bytes)| bytes).sum();
    let person_id = person.person_id.parse().unwrap();
    let mut agents: Vec<_> = expected
        .iter()
        .map(|(agent, bytes)| AgentStorage {
            agent_id: agent.agent().unwrap().parse().unwrap(),
            person_id,
            held_bytes: *bytes,
        })
        .collect();
    agents.sort_by_key(|agent| agent.agent_id);
    assert_eq!(totals.held_bytes, held_bytes);
    let person = PersonStorage {
        person_id,
        held_bytes,
    };
    assert_eq!(totals.by_person, [person]);
    assert_eq!(totals.by_agent, agents);
}

async fn refused_for_scan(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
) -> AgentFileStore {
    let (name, bytes, code, _) = SCAN_REFUSALS[0];
    let file = start_named(store, state, task, name, bytes.len() as u64)
        .await
        .unwrap();
    put(store, task, &file, 0, bytes.to_vec()).await.unwrap();
    let error = report(store, state, task, &file, bytes.len() as u64)
        .await
        .unwrap_err();
    assert_eq!(error.code(), code);
    file
}

fn assert_missing(error: SpaceAccessError) {
    assert!(matches!(error, SpaceAccessError::NotFound));
    assert_eq!(error.problem().unwrap().code.code, "not_found.generic");
}

fn storage_scope(kind: ScopeKind, id: &str) -> Scope {
    Scope {
        kind,
        id: id.parse().unwrap(),
    }
}

fn version_scope(file: &AgentFileStore) -> Scope {
    storage_scope(ScopeKind::Version, &file.id)
}

pub(super) async fn erase_storage_scope(
    tx: &DatabaseTransaction,
    scope: Scope,
    tenant: &str,
    cause: ErasureCause,
) {
    erase(
        tx,
        &registry(),
        &[Erasure {
            scope,
            tenant_id: Some(tenant.parse().unwrap()),
            space_id: (scope.kind == ScopeKind::Space).then_some(scope.id),
            cause,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn tenant_storage_totals_ask_for_retry_when_a_free_is_past_their_position() {
    with_postgres_blob_store(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let file = uploaded(store, &fixture.task("Prefix gap").await, b"held").await;
        let other = super::isolation::other_tenant(fixture).await;
        let pending = start(store, &fixture.state, &fixture.task("Uncommitted").await, 9)
            .await
            .unwrap();
        let ended = version_scope(&pending);
        let freed = version_scope(&file);
        for scope in [ended, freed] {
            erase_with_cause(store, scope, ErasureCause::Removal).await;
        }
        let older = fixture.database.begin().await.unwrap();
        older
            .query_one(
                &Query::select()
                    .expr(Func::cust(Alias::new("pg_current_xact_id")))
                    .to_owned(),
            )
            .await
            .unwrap();
        let port = Arc::new(StoresRecorded::default());
        purge_file_scope(store, &port, &ended, ErasureCause::Removal).await;
        let read = store.runtime.connection().begin().await.unwrap();
        let visible = tenant_storage_in(&read, TENANT_ID).await.unwrap();
        assert_eq!(visible.totals.held_bytes, 4);
        read.rollback().await.unwrap();
        purge_file_scope(store, &port, &freed, ErasureCause::Removal).await;
        let read = store.runtime.connection().begin().await.unwrap();
        assert!(matches!(
            tenant_storage_in(&read, TENANT_ID).await,
            Err(SpaceAccessError::StalePlan)
        ));
        assert_eq!(
            tenant_storage_in(&read, &other.tenant_id)
                .await
                .unwrap()
                .totals,
            StorageTotals::default()
        );
        read.rollback().await.unwrap();
        older.rollback().await.unwrap();
        let events = wait_for_events(&fixture.database, 1, |event| {
            event.kind == FILE_BYTES_FREED.name
        })
        .await
        .unwrap();
        let position = events
            .iter()
            .find(|event| event.kind == FILE_BYTES_FREED.name)
            .unwrap()
            .position;
        let read = fixture.database.begin().await.unwrap();
        let result = tenant_storage_in(&read, TENANT_ID).await.unwrap();
        assert_eq!(result.totals, StorageTotals::default());
        assert!(result.through >= position);
    })
    .await;
}

#[tokio::test]
async fn purge_calls_free_bytes_with_kept_attribution_after_restart() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let file = uploaded(store, &fixture.task("Kept attribution").await, b"saved").await;
        fixture
            .state
            .run_write(async |write| {
                remove_person(write, TENANT_ID, &fixture.person.person_id).await
            })
            .await
            .unwrap();
        create_receipts(&fixture.database).await;
        let scope = version_scope(&file);
        erase_with_cause(store, scope, ErasureCause::Removal).await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        for loss in [false, true] {
            fail_purge_batch(store, scope, &clock, loss).await;
            clock.advance(21);
        }
        let port = Arc::new(StoresRecorded::durable());
        let runner = run_purges(store, port.clone(), fixture.state.events().clone(), clock).await;
        assert_free_event(
            store,
            &file,
            &fixture.agent,
            StorageOrigin::DeletePurgeScopes,
        )
        .await;
        runner.stop().await;
        assert_eq!(
            *port.origins.lock().unwrap(),
            [(scope.id, StorageOrigin::DeletePurgeScopes)]
        );
        assert!(version_was_scrubbed(store, scope.id).await);
    })
    .await;
    with_blob_stores(async |store| {
        assert_covering_purge(store).await;
    })
    .await;
}

pub(super) struct InterruptPurge {
    pub attempted: Arc<Notify>,
    pub expire: Option<Arc<StepClock>>,
    pub commit_first: AtomicBool,
}

impl ChangeConsumer for InterruptPurge {
    fn name(&self) -> &str {
        "interrupt_purge"
    }

    fn in_write<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move {
            if events
                .iter()
                .any(|event| event.kind == FILE_BYTES_FREED.name)
                && !self.commit_first.swap(false, Ordering::SeqCst)
            {
                if let Some(clock) = &self.expire {
                    clock.advance(21);
                    self.attempted.notify_one();
                } else {
                    self.attempted.notify_one();
                    anyhow::bail!("consumer interrupted the purge batch");
                }
            }
            Ok(())
        })
    }
}

async fn fail_purge_batch(store: &StoreFixture, scope: Scope, clock: &Arc<StepClock>, loss: bool) {
    let port = Arc::new(StoresRecorded::durable());
    let attempted = Arc::new(Notify::new());
    let log = EventLog::new(
        vec![Arc::new(InterruptPurge {
            attempted: attempted.clone(),
            expire: loss.then(|| clock.clone()),
            commit_first: AtomicBool::new(false),
        })],
        EventWake::default(),
    );
    let runner = run_purges(store, port.clone(), log, clock.clone()).await;
    timeout(Duration::from_secs(20), attempted.notified())
        .await
        .unwrap();
    runner.stop().await;
    assert_eq!(
        *port.origins.lock().unwrap(),
        [(scope.id, StorageOrigin::DeletePurgeScopes)]
    );
    let database = &store.fixture.database;
    assert!(storage_receipts(database).await.is_empty());
    assert!(
        read_events(database, Position::START, 1_000)
            .await
            .unwrap()
            .iter()
            .all(|e| e.kind != FILE_BYTES_FREED.name)
    );
    assert!(!version_was_scrubbed(store, scope.id).await);
    let row = database
        .query_one(
            &Query::select()
                .column(Alias::new("progress"))
                .from(Alias::new("purge_rows"))
                .and_where(Expr::col(Alias::new("scope_id")).eq(scope.id))
                .to_owned(),
        )
        .await
        .unwrap()
        .unwrap();
    let progress = row.try_get_by_index::<Option<Value>>(0).unwrap();
    assert!(progress.is_none_or(|value| value.get("core.files").is_none()));
}

async fn run_purges(
    store: &StoreFixture,
    port: Arc<StoresRecorded>,
    log: EventLog,
    clock: Arc<StepClock>,
) -> lorebay_jobs::RunningJobs {
    run_jobs(
        store,
        &store.fixture.state,
        lorebay_storage::jobs(
            store.blobs.clone(),
            store_registry(port, log),
            Root::new("lorebay").unwrap(),
            clock,
            (&StorageSettings::default(), DeletionLate::default()),
        ),
    )
    .await
}

async fn assert_covering_purge(store: &StoreFixture) {
    let fixture = &store.fixture;
    fixture.space().await;
    let other = super::isolation::other_tenant(fixture).await;
    let other_agent = fixture.agent_named(&other, "Tenant agent").await;
    create_receipts(&fixture.database).await;
    let port = Arc::new(StoresRecorded::durable());
    for (caller, kind, origin) in [
        (
            &fixture.agent,
            ScopeKind::Space,
            StorageOrigin::DeleteSpaceRows,
        ),
        (
            &other_agent,
            ScopeKind::Tenant,
            StorageOrigin::DeleteTenantRows,
        ),
    ] {
        let task = new_task(&fixture.state, caller, "Covering deletion").await;
        let file = uploaded_as(store, (caller, SPACE), &task, "report.bin", b"saved").await;
        let scope = version_scope(&file);
        let tenant = &caller.tenant_id;
        let owner = storage_scope(
            kind,
            if kind == ScopeKind::Space {
                &file.space_id
            } else {
                tenant
            },
        );
        let tx = fixture.database.begin().await.unwrap();
        erase_storage_scope(&tx, scope, tenant, ErasureCause::Removal).await;
        erase_storage_scope(&tx, owner, tenant, ErasureCause::Deletion).await;
        tx.commit().await.unwrap();
        purge_file_scope(store, &port, &scope, ErasureCause::Removal).await;
        assert!(version_was_scrubbed(store, scope.id).await);
        assert_free_event(store, &file, caller, origin).await;
    }
}

async fn assert_free_event(
    store: &StoreFixture,
    file: &AgentFileStore,
    caller: &Caller,
    origin: StorageOrigin,
) {
    let matches_file = |event: &Event| {
        event.kind == FILE_BYTES_FREED.name && event.metadata["id"] == json!(file.id)
    };
    let db = &store.fixture.database;
    let events = wait_for_events(db, 1, matches_file).await.unwrap();
    let selected: Vec<_> = events.into_iter().filter(matches_file).collect();
    assert_eq!(selected.len(), 1, "each object has one settlement event");
    let event = &selected[0];
    assert_eq!(event.schema_version, 1);
    assert_eq!(event.id.get_version_num(), 7);
    assert_eq!(event.operation, format!("{origin:?}"));
    assert_eq!(event.metadata["bytes"], file.declared_size);
    let space_id =
        (origin == StorageOrigin::DeleteSpaceRows).then(|| file.space_id.parse().unwrap());
    assert_eq!(event.refs, Refs::builder().space_id(space_id).build());
    assert!(
        event.account_id.is_none()
            && event.actor.is_none()
            && event.states.is_none()
            && event.recipients.is_empty()
    );
    assert_eq!(event.tenant_id, Some(caller.tenant_id.parse().unwrap()));
    assert_eq!(event.metadata["person_id"], caller.person_id);
    assert_eq!(event.metadata["agent_id"], caller.agent().unwrap());
    let receipts = storage_receipts(db).await;
    assert!(receipts.contains(&json!({"origin": event.operation, "effect": event.metadata})));
}

async fn version_was_scrubbed(store: &StoreFixture, id: Uuid) -> bool {
    let query = Query::select()
        .expr(Expr::col(Alias::new("erased_at")).is_not_null())
        .from(Alias::new("space_agent_file_version"))
        .and_where(Expr::col(Alias::new("id")).eq(id))
        .to_owned();
    let db = &store.fixture.database;
    let row = db.query_one(&query).await.unwrap().unwrap();
    row.try_get_by_index(0).unwrap()
}

#[tokio::test]
async fn abandoned_store_releases_reservation_without_free() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Reservation ending").await;
        create_receipts(&fixture.database).await;
        let entitlements = Arc::new(StoresRecorded::durable());
        let state = fixture.state_with(Gates {
            entitlements: Some(entitlements.clone()),
            ..Default::default()
        });
        let expired = start(store, &state, &task, 4).await.unwrap();
        expire_store(store, &state, &expired, &entitlements).await;
        let pending = start(store, &state, &task, 4).await.unwrap();
        let refused = refused_for_scan(store, &state, &task).await;
        for file in [&expired, &pending, &refused] {
            let scope = version_scope(file);
            erase_with_cause(store, scope, ErasureCause::Removal).await;
            purge_file_scope(store, &entitlements, &scope, ErasureCause::Removal).await;
            purge_file_scope(store, &entitlements, &scope, ErasureCause::Removal).await;
        }
        let events = wait_for_events(&fixture.database, 3, |e| e.kind == FILE_STORE_ENDED.name)
            .await
            .unwrap();
        let origins = [
            (
                version_scope(&expired).id,
                StorageOrigin::EndAbandonedStores,
            ),
            (version_scope(&refused).id, StorageOrigin::Inline),
            (version_scope(&pending).id, StorageOrigin::DeletePurgeScopes),
        ];
        assert_eq!(*entitlements.origins.lock().unwrap(), origins);
        assert_eq!(
            *entitlements.settled.lock().unwrap(),
            origins.map(|(id, _)| (id, None))
        );
        assert_eq!(storage_receipts(&fixture.database).await.len(), 3);
        assert!(entitlements.freed.lock().unwrap().is_empty());
        let ends: Vec<_> = events
            .iter()
            .filter(|event| event.kind == FILE_STORE_ENDED.name)
            .map(|event| (event.operation.as_str(), event.metadata["store_id"].clone()))
            .collect();
        assert_eq!(
            ends,
            [
                ("EndAbandonedStores", json!(expired.id)),
                ("RefuseAgentFile", json!(refused.id)),
                ("DeletePurgeScopes", json!(pending.id)),
            ]
        );
    })
    .await;
}

#[tokio::test]
async fn purge_of_already_freed_bytes_frees_nothing_again_on_replay() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Single debit").await;
        let file = uploaded(store, &task, b"stored bytes").await;
        create_receipts(&fixture.database).await;
        let port = Arc::new(StoresRecorded::durable());
        let state = fixture.state_with(Gates {
            entitlements: Some(port.clone()),
            personal_context_erasure: Some(fixture.personal_context_erasure.clone()),
            ..Default::default()
        });
        state.run_write(async |write| delete_agent_file(write, &fixture.person, target(&task), &file.key).await).await.unwrap();
        let scope = Scope { kind: ScopeKind::File, id: file.file_id.parse().unwrap() };
        for _ in 0..2 {
            purge_file_scope(store, &port, &scope, ErasureCause::Deletion).await;
            purge_prefix_and_wait(store, &format!("lorebay/tenants/{TENANT_ID}/versions/")).await;
        }
        assert_eq!(*port.origins.lock().unwrap(), [(version_scope(&file).id, StorageOrigin::Inline)]);
        let receipts = storage_receipts(&fixture.database).await;
        assert!(matches!(receipts.as_slice(), [receipt] if receipt["origin"] == "Inline" && receipt["effect"]["bytes"] == 12));
        assert!(read_events(&fixture.database, Position::START, 1_000).await.unwrap().iter().all(|e| e.kind != FILE_BYTES_FREED.name));
    }).await;
}

#[tokio::test]
async fn get_file_storage_splits_current_and_older_bytes_for_leads_only() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = fixture.task("Storage totals").await;
        uploaded_named(store, &task, "notes.txt", b"first").await;
        let latest = uploaded_named(store, &task, "notes.txt", b"second draft").await;
        uploaded_named(store, &task, "other.txt", b"one").await;

        let read = get_file_storage(&fixture.state, &fixture.person, SPACE)
            .await
            .unwrap();

        assert_eq!(read.space_id, latest.space_id);
        assert_eq!((read.current, read.older, read.total), (15, 5, 20));
        assert_eq!(read.limits, None);
        let tx = fixture.database.begin().await.unwrap();
        let recount = space_storage_in(&tx, TENANT_ID, &read.space_id).await;
        assert_eq!(recount.unwrap().held_bytes, read.total);
        tx.rollback().await.unwrap();
        let (contributor, _) = member(fixture, "writer", &[SPACE]).await;
        let (outsider, _) = member(fixture, "visitor", &[]).await;
        for (caller, code) in [
            (&contributor, "access.role_not_allowed"),
            (&fixture.agent, "caller.person_only"),
            (&outsider, "space.not_found"),
        ] {
            let refused = get_file_storage(&fixture.state, caller, SPACE).await;
            assert_eq!(refused.unwrap_err().code(), code);
        }
    })
    .await;
}

#[tokio::test]
async fn get_file_storage_admits_member_once_storage_limit_is_near() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let (contributor, _) = member(fixture, "writer", &[SPACE]).await;
        let showing = |used, included| {
            let entitlements = StoresRecorded {
                storage_limit: Some((used, included)),
                ..Default::default()
            };
            fixture.state_with(Gates {
                entitlements: Some(Arc::new(entitlements)),
                ..Default::default()
            })
        };

        let refused = get_file_storage(&showing(79, 100), &contributor, SPACE).await;
        let unused = get_file_storage(&showing(0, 0), &contributor, SPACE).await;
        let read = get_file_storage(&showing(80, 100), &contributor, SPACE).await;

        assert_eq!(refused.unwrap_err().code(), "access.role_not_allowed");
        assert_eq!(unused.unwrap_err().code(), "access.role_not_allowed");
        let limits = read.unwrap().limits.unwrap();
        assert_eq!(
            (
                limits[0].kind.as_str(),
                limits[0].used,
                limits[0].set_by_code.as_deref(),
                limits[0].set_by_values.get("name"),
            ),
            (
                "storage",
                80,
                Some("test.server"),
                Some(&serde_json::json!("this server")),
            )
        );
    })
    .await;
}

async fn member(fixture: &Fixture, name: &str, spaces: &[&str]) -> (Caller, String) {
    let resolver = Default::default();
    super::helpers::org_member(&fixture.state, &resolver, &fixture.person, name, spaces).await
}

#[tokio::test]
async fn read_agent_file_reports_unread_pdf_pages() {
    with_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let task = new_task(&fixture.state, &fixture.agent, "CJK PDF").await;
        let pdf = include_bytes!("../fixtures/cjk.pdf");
        let file = start_named(store, &fixture.state, &task, "cjk.pdf", pdf.len() as u64)
            .await
            .unwrap();
        put(store, &task, &file, 0, pdf.to_vec()).await.unwrap();
        report(store, &fixture.state, &task, &file, pdf.len() as u64)
            .await
            .unwrap();

        let read = read_agent_file(
            &fixture.state,
            &store.streams,
            &fixture.person,
            &file.file_id,
            None,
        )
        .await
        .unwrap();
        let text = live(read.detail).file.file.text.unwrap();
        assert_eq!(
            text,
            "[Page 1: its text can't be read]\n\
             [Page 2: its text can't be read]\n\
             [Page 3: its text can't be read]\n\
             [Page 4: some of its text can't be read]\n\nPage four\n\n\
             Clean page\n"
        );
        assert_eq!(read.hidden_runs, Some(0));
    })
    .await;
}
