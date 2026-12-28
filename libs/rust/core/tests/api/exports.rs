use std::future::Future;
use std::io::{Cursor, Read};
use std::iter::repeat_with;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize};
use std::time::SystemTime;

use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AllowAll, Caller, CallerPolicy, CallerResolver, CreatedTask, DeclineReason,
    EXPORT_READY, Event, Export, ExportError, ExportRead, ExportScope, ExportState, FileStreams,
    FreshAsk, KnowledgeProposal, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, LinkAddress,
    NewAgentFileLink, NewKnowledgeEntry, OrgRole, PersonRequest, PersonRequestContent,
    PersonRequestRejection, PersonRequestSource, SpaceRole, TaskEnding, TaskFinishInput,
    TaskResultDraft, TaskResultInput, VerifiedAgentOutcome, VerifiedItemInput,
    VersionedKnowledgeTarget, approve_person_request, create_export_in, create_knowledge_entry,
    delete_knowledge_entry, export_location_owners, export_purge_functions, finish_task,
    get_export, link_agent_file, read_export_content, reject_person_request, savable_exports_in,
    submit_person_requests,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall,
};
use lorebay_jobs::Job;
use lorebay_messages::Catalogs;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    DeletionLate, Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, PurgeJob,
    Scope, ScopeChain, ScopeKind, StorageError, erase,
};
use lorebay_types::{Parts, SystemClock};
use opentelemetry::metrics::MeterProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SimpleExpr};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};
use serde_json::Value;
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;
use zip::ZipArchive;

use super::agent_file_stores::support::{LostPart, StoreFixture, bytes, listing};
use super::agent_file_stores::{run_jobs, run_jobs_with, uploaded_as};
use super::helpers::{
    Fixture, Gates, Pause, Records, RefuseRead, SPACE, TIMEOUT, TestCallerResolver, browser,
    change_space_member_role, delete, org_member, space_uuid, target, uid, wait_for_events,
    with_blob_stores, with_local_blob_stores, with_postgres_blob_store,
};
use super::isolation::other_tenant;

struct FreshResolver;

impl CallerResolver for FreshResolver {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }

    fn require_fresh_sign_in_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        _caller: &'a Caller,
        _ask: FreshAsk<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }
}

#[tokio::test]
async fn space_export_includes_knowledge_request_decisions() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let duplicate = create_knowledge(&state, &owner).await;
        let duplicate = KnowledgeTarget::from_reference(duplicate.to_string()).unwrap();
        let note = "The guide already has a worked example.";
        let request = propose_knowledge_batch(&state, &store.fixture.agent)
            .await
            .details;
        let [declined, approved] = request.proposals.as_slice() else {
            panic!("expected two proposals in one request");
        };
        let rejection = PersonRequestRejection::new(
            declined.hash.clone(),
            Some(DeclineReason::Duplicate),
            Some(duplicate.clone()),
            Some(note.into()),
        )
        .unwrap();
        state
            .run_write(async |write| {
                reject_person_request(write, &owner, SPACE, &declined.id, rejection).await
            })
            .await
            .unwrap();
        state
            .run_write(async |write| {
                approve_person_request(
                    write,
                    &owner,
                    SPACE,
                    &approved.id,
                    (approved.hash.clone(), None),
                )
                .await
            })
            .await
            .unwrap();
        let duplicate = VersionedKnowledgeTarget::new(duplicate, 1).unwrap();
        state
            .run_write(async |write| delete_knowledge_entry(write, &owner, SPACE, duplicate).await)
            .await
            .unwrap();

        let export = build_export(store, &state, &owner, ExportScope::Space(SPACE)).await;
        let content =
            read_export_content(&state, &store.streams, &owner, &export.id.to_string(), None)
                .await
                .unwrap();
        let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
        assert_knowledge_decisions(
            &mut zip,
            &request.id,
            [declined, approved],
            (&owner.person_id, note),
        );
    })
    .await;
}

#[tokio::test]
async fn export_omits_address_of_deleted_untitled_link() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let task = store.fixture.task("Cited notes").await;
        let address = "https://example.com/private-notes";
        finish_with_link_as_evidence(&state, &store.fixture, &task, address).await;

        let export = build_export(store, &state, &owner, ExportScope::Space(SPACE)).await;
        let content =
            read_export_content(&state, &store.streams, &owner, &export.id.to_string(), None)
                .await
                .unwrap();
        let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
        let mut text = String::new();
        for index in 0..zip.len() {
            zip.by_index(index)
                .unwrap()
                .read_to_string(&mut text)
                .unwrap();
        }
        assert!(text.contains("Checked the notes"));
        assert!(!text.contains(address));
    })
    .await;
}

async fn finish_with_link_as_evidence(
    state: &LibraryState,
    fixture: &Fixture,
    task: &CreatedTask,
    address: &str,
) {
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .build();
    let file = state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(task), link).await)
        .await
        .unwrap()
        .file;
    let checked = VerifiedItemInput::builder()
        .what("Checked the notes")
        .outcome(VerifiedAgentOutcome::Pass)
        .evidence(Some(file.id))
        .build();
    let draft = TaskResultDraft::builder()
        .headline(Some("Notes".to_owned()))
        .verified(vec![checked])
        .build();
    let ending = TaskFinishInput::builder()
        .result(Some(TaskResultInput::try_new(draft).unwrap()))
        .ending(TaskEnding::Done)
        .build();
    state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), ending).await)
        .await
        .unwrap();
    delete(state, &fixture.person, target(task), &file.key)
        .await
        .unwrap();
}

async fn propose_knowledge_batch(state: &LibraryState, agent: &Caller) -> PersonRequest {
    let contents = ["First guide", "Second guide"].map(|path| PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Body".into()).unwrap(),
        rationale: Some("Improve the guide".into()),
    });
    state
        .run_write(async |write| {
            let source = PersonRequestSource::Space(SPACE);
            submit_person_requests(write, agent, source, contents.into()).await
        })
        .await
        .unwrap()
        .remove(0)
        .person_request
}

fn assert_knowledge_decisions(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    id: &str,
    proposals: [&KnowledgeProposal; 2],
    (owner, note): (&str, &str),
) {
    let data: Value =
        serde_json::from_reader(zip.by_name(&format!("requests/{id}.json")).unwrap()).unwrap();
    let decisions = data["proposals"].as_array().unwrap();
    assert_eq!(decisions.len(), proposals.len());
    assert_eq!(data["decision"], "approve_knowledge");
    assert_eq!(data["resolution_text"], Value::Null);
    let mut markdown = String::new();
    zip.by_name(&format!("requests/{id}.md"))
        .unwrap()
        .read_to_string(&mut markdown)
        .unwrap();
    let duplicate = format!("Duplicate of Release: {note}");
    for (proposal, (code, outcome, reason)) in proposals.into_iter().zip([
        ("decline_knowledge", "Declined", Some(duplicate.as_str())),
        ("approve_knowledge", "Approved", None),
    ]) {
        let decision = decisions
            .iter()
            .find(|item| item["id"] == proposal.id)
            .unwrap();
        assert_eq!(decision["decision"], code);
        assert_eq!(decision["reason"].as_str(), reason);
        assert_eq!(decision["entry_id"], proposal.target.id);
        let key = proposal.target.key.as_deref().unwrap();
        assert_eq!(decision["entry_key"], key);
        assert_eq!(decision["decided_by"], owner);
        assert!(DateTime::parse_from_rfc3339(decision["decided_at"].as_str().unwrap()).is_ok());
        let line = markdown
            .lines()
            .find(|line| line.starts_with(&format!("- {key}: {outcome}")))
            .unwrap();
        assert!(line.contains(owner));
        if let Some(reason) = reason {
            assert!(line.contains(reason));
        }
    }
}

#[tokio::test]
async fn revoke_exports_removes_keys_and_bytes_after_interrupted_batch() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let record_id = create_knowledge(&state, &store.fixture.person).await;
        let built = build_export(
            store,
            &state,
            &store.fixture.person,
            ExportScope::Space(SPACE),
        )
        .await;
        let tenant_id = uid(&store.fixture.person.tenant_id);
        let space_id = space_uuid(&state, &store.fixture.person, SPACE).await;
        seed_revocation_exports(store, &built, (tenant_id, space_id), record_id).await;
        erase_scope(
            store,
            (ScopeKind::Record, record_id),
            tenant_id,
            Some(space_id),
        )
        .await;

        let copy_chain = export_chain(tenant_id, space_id, Uuid::from_u128(1));
        let built_chain = export_chain(tenant_id, space_id, built.id);
        pause_second_revocation_commit(store, &copy_chain, &built_chain).await;

        let revoke = run_jobs(store, &state, vec![core_job("core.revoke_exports")]).await;
        wait_until_erased(store, &built_chain).await;
        let after = get_export(
            &state,
            &store.fixture.person,
            ExportRead::Id(&built.id.to_string()),
        )
        .await
        .unwrap();
        assert!(matches!(after.state, ExportState::Voided));
        revoke.stop().await;

        assert_eq!(listing(store, "").await.len(), 1);
        let purge = run_jobs(store, &state, vec![purge_job(store, export_registry())]).await;
        wait_until(|| async { listing(store, "").await.is_empty() }).await;
        purge.stop().await;
    })
    .await;
}

#[tokio::test]
async fn revoke_exports_catches_up_export_finished_after_position() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let tenant_id = uid(&person.tenant_id);
        let space_id = space_uuid(&state, person, SPACE).await;

        let first = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let record_id = Uuid::now_v7();
        insert_export_contents(store, tenant_id, vec![(first.id, "record", record_id)]).await;
        erase_scope(
            store,
            (ScopeKind::Record, record_id),
            tenant_id,
            Some(space_id),
        )
        .await;

        let records = Records::default();
        let recording = fresh_state(
            store,
            Gates {
                records: Some(records.clone()),
                ..Gates::default()
            },
        );
        let revoke = run_jobs(store, &recording, vec![core_job("core.revoke_exports")]).await;
        wait_until(|| async { records.lock().unwrap().iter().any(Vec::is_empty) }).await;
        revoke.stop().await;
        assert!(matches!(
            store
                .streams
                .keys
                .for_read(&export_chain(tenant_id, space_id, first.id))
                .await,
            Err(StorageError::ScopeErased(_))
        ));

        let late = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        insert_export_contents(store, tenant_id, vec![(late.id, "record", record_id)]).await;
        update_export(
            &store.fixture.database,
            late.id,
            "caught_up_at",
            Expr::val(None::<DateTime<Utc>>),
        )
        .await;

        let revoke = run_jobs(store, &state, vec![core_job("core.revoke_exports")]).await;
        wait_until_erased(store, &export_chain(tenant_id, space_id, late.id)).await;
        let read = get_export(&state, person, ExportRead::Id(&late.id.to_string()))
            .await
            .unwrap();
        assert!(matches!(read.state, ExportState::Voided));
        revoke.stop().await;
    })
    .await;
}

#[tokio::test]
async fn revoke_exports_advances_while_erasures_overlap() {
    with_postgres_blob_store(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let record_id = create_knowledge(&state, &store.fixture.person).await;
        let built = build_export(
            store,
            &state,
            &store.fixture.person,
            ExportScope::Space(SPACE),
        )
        .await;
        let tenant_id = uid(&store.fixture.person.tenant_id);
        let space_id = space_uuid(&state, &store.fixture.person, SPACE).await;
        let built_chain = export_chain(tenant_id, space_id, built.id);

        let tx1 = begin_write(&store.fixture.database).await;
        stage_erasure(
            &tx1,
            (ScopeKind::Record, Uuid::now_v7()),
            tenant_id,
            Some(space_id),
        )
        .await;
        let jobs = run_jobs(store, &state, vec![core_job("core.revoke_exports")]).await;

        let tx2 = begin_write(&store.fixture.database).await;
        stage_erasure(
            &tx2,
            (ScopeKind::Record, record_id),
            tenant_id,
            Some(space_id),
        )
        .await;
        tx1.commit().await.unwrap();

        overlap_erasures_until_erased(store, (tenant_id, space_id), &built_chain, tx2).await;
        jobs.stop().await;
    })
    .await;
}

#[tokio::test]
async fn start_export_frees_scope_of_abandoned_build() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let tenant_id = uid(&store.fixture.person.tenant_id);
        let space_id = space_uuid(&state, &store.fixture.person, SPACE).await;
        let stuck = start_export(&state, &store.fixture.person, ExportScope::Space(SPACE)).await;
        let_time_out(store, stuck.id, "retain_until").await;

        let fresh = start_export(&state, &store.fixture.person, ExportScope::Space(SPACE)).await;
        assert_ne!(fresh.id, stuck.id);

        let record_id = Uuid::now_v7();
        insert_export_contents(store, tenant_id, vec![(fresh.id, "record", record_id)]).await;
        erase_scope(
            store,
            (ScopeKind::Record, record_id),
            tenant_id,
            Some(space_id),
        )
        .await;
        let replacement =
            start_export(&state, &store.fixture.person, ExportScope::Space(SPACE)).await;
        assert_ne!(replacement.id, fresh.id);
    })
    .await;
}

#[tokio::test]
async fn start_export_starts_when_conflicting_export_is_removed() {
    with_postgres_blob_store(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let running = start_export(&state, person, ExportScope::Space(SPACE)).await;
        remove_running_export_after_conflict(&store.fixture.database).await;

        let fresh = start_export(&state, person, ExportScope::Space(SPACE)).await;
        assert_ne!(fresh.id, running.id);
    })
    .await;
}

#[tokio::test]
async fn space_and_tenant_purge_remove_export_bytes() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let admin = Caller {
            org_role: Some(OrgRole::Admin),
            ..store.fixture.person.clone()
        };
        let space_export = build_export(store, &state, &admin, ExportScope::Space(SPACE)).await;
        let space_zips = listing(store, "").await;
        assert_eq!(space_zips.len(), 1);

        let ns_export = build_export(store, &state, &admin, ExportScope::Namespace).await;
        let all_zips = listing(store, "").await;
        assert_eq!(all_zips.len(), 2);
        let ns_zip = all_zips
            .into_iter()
            .find(|loc| loc != &space_zips[0])
            .unwrap();

        let tenant_id = uid(&admin.tenant_id);
        let space_id = space_uuid(&state, &admin, SPACE).await;
        insert_export_contents(
            store,
            tenant_id,
            repeat_with(|| (space_export.id, "file", Uuid::now_v7()))
                .take(10_200)
                .collect(),
        )
        .await;

        let purge = run_jobs(store, &state, vec![purge_job(store, export_registry())]).await;
        erase_scope(
            store,
            (ScopeKind::Space, space_id),
            tenant_id,
            Some(space_id),
        )
        .await;
        wait_until(|| async { listing(store, "").await == vec![ns_zip.clone()] }).await;
        let space_export = space_export.id.to_string();
        let gone = get_export(&state, &admin, ExportRead::Id(&space_export)).await;
        assert!(matches!(gone, Err(ExportError::NotFound)));
        let ns = get_export(&state, &admin, ExportRead::Id(&ns_export.id.to_string()))
            .await
            .unwrap();
        assert!(matches!(ns.state, ExportState::Voided));

        erase_scope(store, (ScopeKind::Tenant, tenant_id), tenant_id, None).await;
        wait_until(|| async { listing(store, "").await.is_empty() }).await;
        let ns_export = ns_export.id.to_string();
        let gone = get_export(&state, &admin, ExportRead::Id(&ns_export)).await;
        assert!(matches!(gone, Err(ExportError::NotFound)));
        purge.stop().await;
    })
    .await;
}

#[tokio::test]
async fn build_exports_publishes_other_tenant_when_oldest_is_stuck() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let _stuck = start_export(&state, &store.fixture.person, ExportScope::Space(SPACE)).await;
        let tenant_id = uid(&store.fixture.person.tenant_id);
        let space_id = space_uuid(&state, &store.fixture.person, SPACE).await;
        erase_scope(
            store,
            (ScopeKind::Space, space_id),
            tenant_id,
            Some(space_id),
        )
        .await;

        let other = other_tenant(&store.fixture).await;
        let second = start_export(&state, &other, ExportScope::Space(SPACE)).await;
        let build = run_jobs(store, &state, vec![core_job("core.build_exports")]).await;
        let ready = wait_ready(&state, &other, second.id).await;
        assert!(matches!(ready.state, ExportState::Ready));
        build.stop().await;
    })
    .await;
}

#[tokio::test]
async fn build_exports_builds_two_namespaces_side_by_side() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let task = store.fixture.task("Export").await;
        let target = (&store.fixture.agent, SPACE);
        uploaded_as(store, target, &task, "report.bin", b"ok").await;
        let state = fresh_state(store, Gates::default());
        let admin = Caller {
            org_role: Some(OrgRole::Admin),
            ..store.fixture.person.clone()
        };
        let pause = Pause::default();
        let build = run_jobs_with(
            store,
            parts_holding_first_read(store, &state, &pause),
            vec![core_job("core.build_exports")],
        )
        .await;
        start_export(&state, &store.fixture.person, ExportScope::Space(SPACE)).await;
        pause.reached().await;

        let own = start_export(&state, &admin, ExportScope::Namespace).await;
        let other = other_tenant(&store.fixture).await;
        let others = start_export(&state, &other, ExportScope::Space(SPACE)).await;
        wait_ready(&state, &other, others.id).await;

        let waiting = get_export(&state, &admin, ExportRead::Id(&own.id.to_string()))
            .await
            .unwrap();
        assert!(matches!(waiting.state, ExportState::Running));
        pause.release();
        wait_ready(&state, &admin, own.id).await;
        build.stop().await;
    })
    .await;
}

fn parts_holding_first_read(store: &StoreFixture, state: &LibraryState, pause: &Pause) -> Parts {
    let held = Arc::new(LostPart {
        inner: store.blobs.clone(),
        fail: AtomicBool::new(false),
        calls: AtomicUsize::new(0),
        aborts: AtomicUsize::new(0),
        erase_on_create: None,
        before_read: Some(pause.gate()),
    });
    let keys = store.streams.keys.clone();
    let mut parts = Parts::default();
    parts.insert(state.clone());
    parts.insert(FileStreams::new(held, keys, store.streams.root.clone()));
    parts
}

#[tokio::test]
async fn get_export_returns_export_created_last_when_start_times_are_reversed() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let first = build_export(
            store,
            &state,
            &store.fixture.person,
            ExportScope::Space(SPACE),
        )
        .await;
        update_export(
            &store.fixture.database,
            first.id,
            "started_at",
            Expr::val((Utc::now() + TimeDelta::minutes(1)).fixed_offset()),
        )
        .await;

        let second = start_export(&state, &store.fixture.person, ExportScope::Space(SPACE)).await;
        let running = get_export(
            &state,
            &store.fixture.person,
            ExportRead::Scope(ExportScope::Space(SPACE)),
        )
        .await
        .unwrap();
        assert_eq!(running.id, second.id);
        assert!(matches!(running.state, ExportState::Running));

        let build = run_jobs(store, &state, vec![core_job("core.build_exports")]).await;
        wait_ready(&state, &store.fixture.person, second.id).await;
        let ready = get_export(
            &state,
            &store.fixture.person,
            ExportRead::Scope(ExportScope::Space(SPACE)),
        )
        .await
        .unwrap();
        assert_eq!(ready.id, second.id);
        assert!(matches!(ready.state, ExportState::Ready));
        build.stop().await;
    })
    .await;
}

#[tokio::test]
async fn build_exports_tells_starter_about_export_started_on_web() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let starter = browser(&store.fixture.person);
        let told = ready_recipients(store, &state, &starter).await;
        assert_eq!(told, [uid(starter.person_id())]);
    })
    .await;
}

#[tokio::test]
async fn build_exports_tells_nobody_about_export_started_from_cli() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let starter = Caller {
            channel: Some(ActorChannel::Cli),
            ..store.fixture.person.clone()
        };
        let told = ready_recipients(store, &state, &starter).await;
        assert!(told.is_empty(), "{told:?}");
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_export_when_starter_lost_permission() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let admin = Caller {
            org_role: Some(OrgRole::Admin),
            ..store.fixture.person.clone()
        };
        let export = build_export(store, &state, &admin, ExportScope::Namespace).await;
        assert!(savable(store, &admin, export.id).await);

        let member = Caller {
            org_role: Some(OrgRole::Member),
            ..admin
        };
        assert!(!savable(store, &member, export.id).await);
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_voided_export() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let record_id = create_knowledge(&state, person).await;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        assert!(savable(store, person, export.id).await);

        let space_id = space_uuid(&state, person, SPACE).await;
        let removed = (ScopeKind::Record, record_id);
        erase_scope(store, removed, uid(&person.tenant_id), Some(space_id)).await;
        assert!(!savable(store, person, export.id).await);
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_export_when_org_was_deleted() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        assert!(savable(store, person, export.id).await);

        let tenant_id = uid(&person.tenant_id);
        erase_scope(store, (ScopeKind::Tenant, tenant_id), tenant_id, None).await;
        assert!(!savable(store, person, export.id).await);
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_export_for_caller_of_another_org() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        assert!(savable(store, person, export.id).await);

        let stranger = other_tenant(&store.fixture).await;
        assert!(!savable(store, &stranger, export.id).await);
    })
    .await;
}

#[tokio::test]
async fn build_exports_tells_nobody_when_export_created_event_is_missing() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let starter = browser(&store.fixture.person);
        let export = start_export(&state, &starter, ExportScope::Space(SPACE)).await;
        let created = Expr::col(Alias::new("kind")).eq("export.created");
        let mut delete = Query::delete();
        delete.from_table(Alias::new("event")).and_where(created);
        store.fixture.database.execute(&delete).await.unwrap();

        let build = run_jobs(store, &state, vec![core_job("core.build_exports")]).await;
        wait_ready(&state, &starter, export.id).await;
        build.stop().await;
        let told = recipients(store, export.id).await;
        assert!(told.is_empty(), "{told:?}");
    })
    .await;
}

#[tokio::test]
async fn read_export_content_gives_nothing_to_starter_who_lost_permission() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let admin = Caller {
            org_role: Some(OrgRole::Admin),
            ..store.fixture.person.clone()
        };
        let export = build_export(store, &state, &admin, ExportScope::Namespace).await;
        let id = export.id.to_string();
        let served = read_export_content(&state, &store.streams, &admin, &id, None).await;
        assert!(served.is_ok());

        let member = Caller {
            org_role: Some(OrgRole::Member),
            ..admin
        };
        let refused = read_export_content(&state, &store.streams, &member, &id, None).await;
        assert!(matches!(refused, Err(ExportError::NotFound)));
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_export_when_host_refuses_its_download() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let refusing = RefuseRead {
            operation: "get_export_content",
            space_id: None,
        };
        let tx = store.fixture.database.begin().await.unwrap();
        let asked = (&refusing as &dyn CallerPolicy, &Catalogs::new(&[]));
        let found = savable_exports_in(&tx, asked, person, &[export.id]).await;
        assert!(found.unwrap().is_empty());
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_expired_export() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let past = Expr::val((Utc::now() - TimeDelta::hours(1)).fixed_offset());
        update_export(&store.fixture.database, export.id, "expires_at", past).await;
        assert!(!savable(store, person, export.id).await);
    })
    .await;
}

#[tokio::test]
async fn savable_exports_leaves_out_export_when_starter_is_no_longer_space_owner() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = &store.fixture.person;
        let resolver = TestCallerResolver::default();
        let (starter, _) = org_member(&state, &resolver, owner, "starter", &[SPACE]).await;
        let role = |role| change_space_member_role(&state, owner, SPACE, "starter", role);
        role(SpaceRole::Owner).await.unwrap();
        let export = build_export(store, &state, &starter, ExportScope::Space(SPACE)).await;
        assert!(savable(store, &starter, export.id).await);

        role(SpaceRole::Contributor).await.unwrap();
        assert!(!savable(store, &starter, export.id).await);
    })
    .await;
}

#[tokio::test]
async fn read_export_content_says_expired_to_starter_of_expired_export() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let_time_out(store, export.id, "expires_at").await;
        let id = export.id.to_string();
        let refused = read_export_content(&state, &store.streams, person, &id, None).await;
        let problem = refused.err().and_then(|error| error.problem()).unwrap();
        assert_eq!(problem.code.code, "export.expired");
    })
    .await;
}

#[tokio::test]
async fn read_export_content_gives_nothing_about_expired_export_to_another_member() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = &store.fixture.person;
        let resolver = TestCallerResolver::default();
        let (member, _) = org_member(&state, &resolver, owner, "member", &[SPACE]).await;
        let export = build_export(store, &state, owner, ExportScope::Space(SPACE)).await;
        let_time_out(store, export.id, "expires_at").await;
        let id = export.id.to_string();
        let refused = read_export_content(&state, &store.streams, &member, &id, None).await;
        assert!(matches!(refused, Err(ExportError::NotFound)));
    })
    .await;
}

#[tokio::test]
async fn read_export_content_says_voided_before_expired_or_asking_to_sign_in() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let record_id = create_knowledge(&state, person).await;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let space_id = space_uuid(&state, person, SPACE).await;
        let removed = (ScopeKind::Record, record_id);
        erase_scope(store, removed, uid(&person.tenant_id), Some(space_id)).await;
        let_time_out(store, export.id, "expires_at").await;

        // Without `fresh_state`, every sign-in is too old to save a file.
        let stale = store.fixture.state_with(Gates::default());
        let id = export.id.to_string();
        let refused = read_export_content(&stale, &store.streams, person, &id, None).await;
        assert!(matches!(refused, Err(ExportError::Voided { .. })));
    })
    .await;
}

#[tokio::test]
async fn retain_exports_removes_record_only_when_kept_period_is_over() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let kept = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let old = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        for (export, days) in [(&kept, 9), (&old, 39)] {
            let past = Expr::val((Utc::now() - TimeDelta::days(days)).fixed_offset());
            for column in ["expires_at", "retain_until"] {
                update_export(&store.fixture.database, export.id, column, past.clone()).await;
            }
        }
        let (kept, old) = (kept.id.to_string(), old.id.to_string());

        let retention = run_jobs(store, &state, vec![core_job("core.retain_exports")]).await;
        wait_until(|| async {
            let read = read_export_content(&state, &store.streams, person, &old, None).await;
            matches!(read, Err(ExportError::NotFound))
        })
        .await;

        let refused = read_export_content(&state, &store.streams, person, &kept, None).await;
        let problem = refused.err().and_then(|error| error.problem()).unwrap();
        assert_eq!(problem.code.code, "export.expired");
        retention.stop().await;
    })
    .await;
}

#[tokio::test]
async fn get_export_by_scope_returns_failed_export_over_earlier_ready_one() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let later = start_export(&state, person, ExportScope::Space(SPACE)).await;
        let_time_out(store, later.id, "retain_until").await;

        let scope = ExportRead::Scope(ExportScope::Space(SPACE));
        let read = get_export(&state, person, scope).await.unwrap();
        assert_eq!(read.id, later.id);
    })
    .await;
}

#[tokio::test]
async fn get_export_reports_export_never_built_as_failed() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = start_export(&state, person, ExportScope::Space(SPACE)).await;
        let_time_out(store, export.id, "retain_until").await;
        let id = export.id.to_string();
        let scope = ExportRead::Scope(ExportScope::Space(SPACE));
        for read in [ExportRead::Id(&id), scope] {
            let failed = get_export(&state, person, read).await.unwrap();
            assert!(matches!(failed.state, ExportState::Failed));
        }
    })
    .await;
}

#[tokio::test]
async fn get_export_by_scope_reports_voided_export_past_its_keeping() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let record_id = create_knowledge(&state, person).await;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        let space_id = space_uuid(&state, person, SPACE).await;
        let removed = (ScopeKind::Record, record_id);
        erase_scope(store, removed, uid(&person.tenant_id), Some(space_id)).await;
        let_time_out(store, export.id, "expires_at").await;

        let scope = ExportRead::Scope(ExportScope::Space(SPACE));
        let read = get_export(&state, person, scope).await.unwrap();
        assert_eq!(read.id, export.id);
        assert!(matches!(read.state, ExportState::Voided));
    })
    .await;
}

/// Builds the caller's space export and returns whom its ready event tells.
async fn ready_recipients(
    store: &StoreFixture,
    state: &LibraryState,
    caller: &Caller,
) -> Vec<Uuid> {
    let export = build_export(store, state, caller, ExportScope::Space(SPACE)).await;
    recipients(store, export.id).await
}

async fn recipients(store: &StoreFixture, id: Uuid) -> Vec<Uuid> {
    let ready = |event: &Event| {
        let record = event.refs.record.as_ref();
        event.kind == EXPORT_READY.name && record.is_some_and(|record| record.id == id)
    };
    let events = wait_for_events(&store.fixture.database, 1, ready)
        .await
        .unwrap();
    events.into_iter().find(ready).unwrap().recipients
}

async fn savable(store: &StoreFixture, caller: &Caller, id: Uuid) -> bool {
    let tx = store.fixture.database.begin().await.unwrap();
    let asked = (&AllowAll as &dyn CallerPolicy, &Catalogs::new(&[]));
    let found = savable_exports_in(&tx, asked, caller, &[id]).await.unwrap();
    found.contains_key(&id)
}

pub(crate) fn fresh_state(store: &StoreFixture, gates: Gates) -> LibraryState {
    store.fixture.state_with(Gates {
        caller: Some(Arc::new(FreshResolver)),
        ..gates
    })
}

fn export_key(caller: &Caller) -> KeyedWrite {
    let call = RouteCall::builder()
        .method("POST")
        .route("/v1/namespaces/{namespace}/exports")
        .tenant_id(Some(uid(&caller.tenant_id)))
        .build();
    KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(uid(caller.person_id())))
        .key(IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY).unwrap())
        .digest(RequestDigest::route_only(&call).unwrap())
        .call(call)
        .received_at(SystemTime::now())
        .build()
}

async fn try_start_export(
    state: &LibraryState,
    caller: &Caller,
    scope: ExportScope<'_>,
) -> Result<Export, ExportError> {
    state
        .run_write(async |write| {
            create_export_in(write, caller, scope, Some(&export_key(caller))).await
        })
        .await
}

async fn start_export(state: &LibraryState, caller: &Caller, scope: ExportScope<'_>) -> Export {
    try_start_export(state, caller, scope).await.unwrap()
}

async fn wait_ready(state: &LibraryState, caller: &Caller, id: Uuid) -> Export {
    timeout(TIMEOUT, async {
        loop {
            let export = get_export(state, caller, ExportRead::Id(&id.to_string()))
                .await
                .unwrap();
            if matches!(export.state, ExportState::Ready) {
                return export;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

pub(crate) async fn build_export(
    store: &StoreFixture,
    state: &LibraryState,
    caller: &Caller,
    scope: ExportScope<'_>,
) -> Export {
    let build = run_jobs(store, state, vec![core_job("core.build_exports")]).await;
    let export = start_export(state, caller, scope).await;
    let ready = wait_ready(state, caller, export.id).await;
    build.stop().await;
    ready
}

fn core_job(key: &str) -> Arc<dyn Job> {
    lorebay_core::jobs()
        .into_iter()
        .find(|job| job.key() == key)
        .unwrap()
}

fn export_registry() -> ErasureRegistry {
    ErasureRegistry::new(
        [lorebay_storage::purge_functions(), export_purge_functions()].concat(),
        export_location_owners(),
    )
    .unwrap()
}

fn purge_job(store: &StoreFixture, registry: ErasureRegistry) -> Arc<dyn Job> {
    Arc::new(PurgeJob::new(
        store.blobs.clone(),
        registry,
        Arc::new(SystemClock),
        SdkMeterProvider::default().meter("test"),
        (&StorageSettings::default(), DeletionLate::default()),
    ))
}

fn export_chain(tenant_id: Uuid, space_id: Uuid, export_id: Uuid) -> ScopeChain {
    let scopes = [
        (ScopeKind::Tenant, tenant_id),
        (ScopeKind::Space, space_id),
        (ScopeKind::Export, export_id),
    ]
    .map(|(kind, id)| Scope { kind, id })
    .to_vec();
    ScopeChain::new(scopes).unwrap()
}

async fn create_knowledge(state: &LibraryState, caller: &Caller) -> Uuid {
    let entry = NewKnowledgeEntry::new(
        "Release".to_owned(),
        None,
        "Release notes".to_owned(),
        "Body".to_owned(),
    )
    .unwrap();
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| create_knowledge_entry(write, caller, SPACE, entry).await)
        .await
        .unwrap()
    else {
        panic!("expected direct knowledge creation");
    };
    uid(&written.entry.id)
}

async fn begin_write(db: &DatabaseConnection) -> DatabaseTransaction {
    db.begin_with_options(TransactionOptions {
        sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
        ..Default::default()
    })
    .await
    .unwrap()
}

async fn stage_erasure(
    tx: &impl ConnectionTrait,
    (kind, id): (ScopeKind, Uuid),
    tenant_id: Uuid,
    space_id: Option<Uuid>,
) {
    erase(
        tx,
        &export_registry(),
        &[Erasure {
            scope: Scope { kind, id },
            tenant_id: Some(tenant_id),
            space_id,
            cause: if kind == ScopeKind::Record {
                ErasureCause::Removal
            } else {
                ErasureCause::Deletion
            },
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
}

async fn erase_scope(
    store: &StoreFixture,
    scope: (ScopeKind, Uuid),
    tenant_id: Uuid,
    space_id: Option<Uuid>,
) {
    let tx = begin_write(&store.fixture.database).await;
    stage_erasure(&tx, scope, tenant_id, space_id).await;
    tx.commit().await.unwrap();
}

async fn let_time_out(store: &StoreFixture, id: Uuid, column: &str) {
    let past = Expr::val((Utc::now() - TimeDelta::hours(1)).fixed_offset());
    update_export(&store.fixture.database, id, column, past).await;
}

async fn update_export(db: &DatabaseConnection, id: Uuid, column: &str, value: SimpleExpr) {
    db.execute(
        Query::update()
            .table(Alias::new("export"))
            .value(Alias::new(column), value)
            .and_where(Expr::col(Alias::new("id")).eq(id)),
    )
    .await
    .unwrap();
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no statement trigger with a transition table"
)]
async fn remove_running_export_after_conflict(db: &DatabaseConnection) {
    db.execute_unprepared(
        "CREATE FUNCTION remove_running_export_after_conflict() RETURNS trigger
        LANGUAGE plpgsql AS $$
        BEGIN
            IF NOT EXISTS (SELECT 1 FROM inserted_exports) THEN
                DELETE FROM export WHERE running_scope IS NOT NULL;
            END IF;
            RETURN NULL;
        END;
        $$;

        CREATE TRIGGER remove_running_export_after_conflict AFTER INSERT ON export
        REFERENCING NEW TABLE AS inserted_exports
        FOR EACH STATEMENT EXECUTE FUNCTION remove_running_export_after_conflict();",
    )
    .await
    .unwrap();
}

async fn seed_revocation_exports(
    store: &StoreFixture,
    built: &Export,
    (tenant_id, space_id): (Uuid, Uuid),
    record_id: Uuid,
) {
    let now = Utc::now().fixed_offset();
    let ready = built.ready_at.unwrap().0.fixed_offset();
    update_export(
        &store.fixture.database,
        built.id,
        "caught_up_at",
        Expr::val(now),
    )
    .await;

    let mut rows = Query::insert();
    rows.into_table(Alias::new("export")).columns(
        [
            "id",
            "tenant_id",
            "space_id",
            "started_by",
            "started_at",
            "ready_at",
            "expires_at",
            "retain_until",
            "caught_up_at",
            "revocation_since",
        ]
        .map(Alias::new),
    );
    for id in (1..=100).map(Uuid::from_u128) {
        rows.values_panic([
            Expr::val(id),
            Expr::val(tenant_id),
            Expr::val(Some(space_id)),
            Expr::val(built.started_by),
            Expr::val(built.started_at.0.fixed_offset()),
            Expr::val(Some(ready)),
            Expr::val(Some(built.expires_at.unwrap().0.fixed_offset())),
            Expr::val(ready + TimeDelta::days(8)),
            Expr::val(Some(now)),
            Expr::val(DateTime::UNIX_EPOCH.fixed_offset()),
        ]);
    }
    store.fixture.database.execute(&rows).await.unwrap();
    insert_export_contents(
        store,
        tenant_id,
        (1..=100)
            .map(|id| (Uuid::from_u128(id), "record", record_id))
            .collect(),
    )
    .await;

    store
        .streams
        .keys
        .for_write(&export_chain(tenant_id, space_id, Uuid::from_u128(1)))
        .await
        .unwrap();
}

async fn pause_second_revocation_commit(
    store: &StoreFixture,
    copy_chain: &ScopeChain,
    built_chain: &ScopeChain,
) {
    let pause = Pause::default();
    let gate = pause.gate();
    let gated = fresh_state(
        store,
        Gates {
            before_commit_number: Some((2, pause.gate())),
            ..Gates::default()
        },
    );
    let jobs = run_jobs(store, &gated, vec![core_job("core.revoke_exports")]).await;
    drop(gated);
    pause.reached().await;
    assert!(matches!(
        store.streams.keys.for_read(copy_chain).await,
        Err(StorageError::ScopeErased(_))
    ));
    assert!(store.streams.keys.for_read(built_chain).await.is_ok());
    drop(jobs);
    wait_until(|| async { Arc::strong_count(&gate) == 2 }).await;
    drop(pause);
    assert!(store.streams.keys.for_read(built_chain).await.is_ok());
}

async fn insert_export_contents(
    store: &StoreFixture,
    tenant_id: Uuid,
    rows: Vec<(Uuid, &str, Uuid)>,
) {
    for batch in rows.chunks(200) {
        let mut index = Query::insert();
        index
            .into_table(Alias::new("export_contents"))
            .columns(["tenant_id", "export_id", "scope_kind", "scope_id"].map(Alias::new));
        for &(export_id, scope_kind, scope_id) in batch {
            index.values_panic([
                Expr::val(tenant_id),
                Expr::val(export_id),
                Expr::val(scope_kind),
                Expr::val(scope_id),
            ]);
        }
        store.fixture.database.execute(&index).await.unwrap();
    }
}

async fn overlap_erasures_until_erased(
    store: &StoreFixture,
    (tenant_id, space_id): (Uuid, Uuid),
    built_chain: &ScopeChain,
    prev_tx: DatabaseTransaction,
) {
    let mut prev_tx = Some(prev_tx);
    let result = timeout(TIMEOUT, async {
        loop {
            if matches!(
                store.streams.keys.for_read(built_chain).await,
                Err(StorageError::ScopeErased(_))
            ) {
                break;
            }
            let next_tx = begin_write(&store.fixture.database).await;
            stage_erasure(
                &next_tx,
                (ScopeKind::Record, Uuid::now_v7()),
                tenant_id,
                Some(space_id),
            )
            .await;
            prev_tx.take().unwrap().commit().await.unwrap();
            prev_tx = Some(next_tx);
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    if let Some(tx) = prev_tx.take() {
        tx.commit().await.unwrap();
    }
    result.unwrap();
}

async fn wait_until<F: Future<Output = bool>>(mut ready: impl FnMut() -> F) {
    timeout(TIMEOUT, async {
        while !ready().await {
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
}

async fn wait_until_erased(store: &StoreFixture, chain: &ScopeChain) {
    wait_until(|| async {
        matches!(
            store.streams.keys.for_read(chain).await,
            Err(StorageError::ScopeErased(_))
        )
    })
    .await;
}
