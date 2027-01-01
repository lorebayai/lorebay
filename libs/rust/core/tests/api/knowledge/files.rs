use std::sync::Arc;
use std::time::SystemTime;

use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileError, AgentFileName, ApprovePersonRequestOutcome, AttachKnowledgeInput,
    AttachmentKind, CallTarget, Caller, CompletedUpload, CreatedTask, DisplayNameChange, FileAt,
    FileDetailBody, FileStreams, KNOWLEDGE_FILE_ATTACHED, KNOWLEDGE_PROPOSED, KnowledgeChanges,
    KnowledgeProposal, KnowledgeTarget, KnowledgeWriteOutcome, PersonRequestContent,
    PersonRequestError, PersonRequestRejection, PersonRequestSource, RequestWords, SpaceRole,
    StorePart, StoreReport, TaskError, VersionedKnowledgeTarget, WriteCall, WriteOperation,
    Written, approve_person_request, change_knowledge_entry, complete_upload,
    prepare_agent_file_report, put_agent_file_part, read_knowledge_entry, read_person_request,
    read_space_file_detail, reject_person_request, start_knowledge_file, submit_person_request,
    withdraw_file_report, write_once,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall,
};
use lorebay_storage::BlobStore;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, TransactionTrait};
use uuid::Uuid;

use super::erase_proposal::erase_text;
use super::{Fixture, SPACE, create, member, person, with_postgres, with_sqlite};
use crate::helpers::{
    JournalingBlobStore, target as task_target, wait_for_database_lock_waiters, wait_for_events,
};
use crate::person_requests::approve;
use crate::saved_outline;

mod changes;
mod listing;

#[tokio::test]
async fn lead_attachment_is_on_the_new_knowledge_version() {
    with_sqlite(async |fixture, _| lead_attachment(fixture).await).await;
    with_postgres(lead_attachment).await;
}

async fn lead_attachment(fixture: &Fixture) {
    fixture.space().await;
    let entry = create(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Summary",
        "Details",
    )
    .await
    .unwrap();
    let target = KnowledgeTarget::from_reference(entry.id.clone()).unwrap();
    let (task, since) = outline_with_pending_delete(fixture, target.clone()).await;
    let attached = attach(fixture, fixture.person.clone(), (&entry.id, 1)).await;
    let current = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target)
        .await
        .unwrap();
    assert_eq!(current.version, Some(2));
    assert_eq!(
        current.files[0].id.to_string(),
        attached.file.as_ref().unwrap().id
    );
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == KNOWLEDGE_FILE_ATTACHED.name
    })
    .await
    .unwrap();
    let delta = saved_outline(fixture, &fixture.state, &task, Some(&since)).await;
    assert!(
        matches!(delta, Err(TaskError::Validation { field: "since", .. })),
        "{delta:?}"
    );
}

async fn outline_with_pending_delete(
    fixture: &Fixture,
    target: KnowledgeTarget,
) -> (CreatedTask, String) {
    let task = fixture.task("Review guide").await;
    let delete = PersonRequestContent::Delete {
        target: VersionedKnowledgeTarget::new(target, 1).unwrap(),
        rationale: Some("The guide describes a retired procedure.".into()),
    };
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(task_target(&task)),
                delete,
            )
            .await
        })
        .await
        .unwrap();
    wait_for_events(&fixture.database, 1, |event| {
        event.kind == KNOWLEDGE_PROPOSED.name
    })
    .await
    .unwrap();
    let outline = saved_outline(fixture, &fixture.state, &task, None)
        .await
        .unwrap();
    (task, outline.revision)
}

#[tokio::test]
async fn viewer_cannot_read_a_waiting_knowledge_attachment() {
    with_sqlite(async |fixture, _| waiting_file_visibility(fixture).await).await;
    with_postgres(waiting_file_visibility).await;
}

async fn waiting_file_visibility(fixture: &Fixture) {
    fixture.space().await;
    let entry = create(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Summary",
        "Details",
    )
    .await
    .unwrap();
    let editor = person(fixture, "editor").await.unwrap();
    member(fixture, "editor", SpaceRole::Contributor)
        .await
        .unwrap();
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    let upload = attach(fixture, editor, (&entry.id, 1)).await;
    let at = FileAt {
        space: SPACE,
        file: &upload.file.as_ref().unwrap().id,
    };
    let detail = read_space_file_detail(&fixture.state, &fixture.person, at.clone(), None)
        .await
        .unwrap();
    let FileDetailBody::Live(detail) = detail else {
        panic!("expected a live attachment");
    };
    assert_eq!(
        detail.attached_to.as_ref().unwrap().kind,
        AttachmentKind::Proposal
    );
    let refused = read_space_file_detail(&fixture.state, &viewer, at.clone(), None).await;
    assert!(matches!(refused, Err(AgentFileError::NotFound)));
    let refused = fixture
        .state
        .run_write(async |write| withdraw_file_report(write, &viewer, at).await)
        .await;
    assert!(matches!(refused, Err(AgentFileError::NotFound)));
    let KnowledgeWriteOutcome::Proposed(request) = upload.outcome else {
        panic!("expected a proposal");
    };
    let child = &request.person_request.details.proposals[0];
    assert_attachment_approval_event(fixture, child, &entry.id).await;
}

async fn assert_attachment_approval_event(
    fixture: &Fixture,
    child: &KnowledgeProposal,
    entry_id: &str,
) {
    let outcome = fixture
        .state
        .run_write(async |write| {
            approve_person_request(
                write,
                &fixture.person,
                SPACE,
                &child.id,
                (child.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
    let ApprovePersonRequestOutcome::Done {
        applied: Some(applied),
        ..
    } = outcome
    else {
        panic!("expected an applied version");
    };
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "knowledge.file_attached"
    })
    .await
    .unwrap();
    let event = events
        .iter()
        .find(|event| event.kind == "knowledge.file_attached")
        .unwrap();
    let record = event.refs.record.as_ref().unwrap();
    assert_eq!(record.kind, "knowledge");
    assert_eq!(record.id.to_string(), entry_id);
    assert_eq!(event.refs.version, Some(2));
    assert_eq!(
        event.metadata["version_id"].as_str(),
        Some(applied.version_id.as_str())
    );
}

#[tokio::test]
async fn attachment_removal_journals_each_file_on_keyed_retry() {
    with_sqlite(async |fixture, _| assert_removal_retry(fixture).await).await;
    with_postgres(assert_removal_retry).await;
}

async fn assert_removal_retry(fixture: &Fixture) {
    fixture.space().await;
    let owner = &fixture.person;
    let entry = create(&fixture.state, owner, "Guide", "Summary", "Details")
        .await
        .unwrap();
    for version in 1..=2 {
        attach(fixture, owner.clone(), (&entry.id, version)).await;
    }
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::from_reference(entry.id.clone()).unwrap(),
        3,
    )
    .unwrap();
    let keyed = removal_key(owner, &entry.id);
    let call = WriteCall::builder()
        .caller(owner)
        .keyed(Some(&keyed))
        .operation(WriteOperation::ChangeKnowledgeEntry)
        .target(CallTarget::Space(SPACE))
        .build();
    let blobs = Arc::new(JournalingBlobStore::default());
    fixture
        .personal_context_erasure
        .attach_journal(fixture.runtime.clone(), blobs.clone());
    blobs.set_fail_append(true);
    assert!(
        remove_files(fixture, call.clone(), target.clone())
            .await
            .is_err()
    );
    assert!(
        blobs
            .list_journal("", None)
            .await
            .unwrap()
            .entries
            .is_empty()
    );
    blobs.set_fail_append(false);
    assert!(matches!(
        remove_files(fixture, call, target).await.unwrap(),
        Written::Repeated(_)
    ));
    assert_eq!(blobs.list_journal("", None).await.unwrap().entries.len(), 2);
}

#[tokio::test]
async fn direct_proposal_submission_honors_retained_file_ids() {
    with_sqlite(async |fixture, _| assert_direct_proposal_removal(fixture).await).await;
    with_postgres(assert_direct_proposal_removal).await;
}

async fn assert_direct_proposal_removal(fixture: &Fixture) {
    fixture.space().await;
    let owner = &fixture.person;
    let entry = create(&fixture.state, owner, "Guide", "Summary", "Details")
        .await
        .unwrap();
    attach(fixture, owner.clone(), (&entry.id, 1)).await;
    let contributor = person(fixture, "editor").await.unwrap();
    member(fixture, "editor", SpaceRole::Contributor)
        .await
        .unwrap();
    let target = KnowledgeTarget::from_reference(entry.id).unwrap();
    let request = fixture
        .state
        .run_write(async |write| {
            let target = VersionedKnowledgeTarget::new(target.clone(), 2)?;
            let changes = retain_no_files()?;
            submit_person_request(
                write,
                &contributor,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target,
                    changes,
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let proposal = &request.person_request.details.proposals[0];
    approve(
        &fixture.state,
        owner,
        &request.proposal_ids[0],
        proposal.hash.clone(),
    )
    .await
    .unwrap();
    let entry = read_knowledge_entry(&fixture.state, owner, SPACE, target)
        .await
        .unwrap();
    assert!(entry.files.is_empty());
}

#[tokio::test]
async fn declined_attachment_keeps_its_name_in_request_history() {
    with_sqlite(async |fixture, _| assert_declined_file_history(fixture).await).await;
    with_postgres(assert_declined_file_history).await;
}

async fn assert_declined_file_history(fixture: &Fixture) {
    fixture.space().await;
    let owner = &fixture.person;
    let entry = create(&fixture.state, owner, "Guide", "Summary", "Details")
        .await
        .unwrap();
    let contributor = person(fixture, "editor").await.unwrap();
    member(fixture, "editor", SpaceRole::Contributor)
        .await
        .unwrap();
    let attachment = attach(fixture, contributor.clone(), (&entry.id, 1)).await;
    let KnowledgeWriteOutcome::Proposed(request) = attachment.outcome else {
        panic!("expected a proposal");
    };
    let child = &request.person_request.details.proposals[0];
    decline_attachment(fixture, child).await.unwrap();
    let request = read_person_request(
        &fixture.state,
        &contributor,
        SPACE,
        &request.person_request.details.id,
    )
    .await
    .unwrap();
    let Some(RequestWords::Proposal(words)) = request.details.words else {
        panic!("expected proposal history");
    };
    let listed = &request.details.proposals[0].attached;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, attachment.file.as_ref().unwrap().id);
    assert_eq!(listed[0].short_link, None);
    let lines = &words.proposals[0].difference;
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains(&attachment.file.as_ref().unwrap().name));
    assert!(!lines[0].contains("]("));

    let file = attachment.file.as_ref().unwrap().id.parse().unwrap();
    let proposed = Some(attachment.file.as_ref().unwrap().name.clone());
    assert_eq!(
        stored_names(fixture, file).await,
        [proposed.clone(), proposed]
    );
    erase_text(&fixture.state, owner, (&child.id, "Guide"))
        .await
        .unwrap();
    let key = Some(attachment.file.as_ref().unwrap().key.clone());
    assert_eq!(stored_names(fixture, file).await, [key.clone(), key]);
}

async fn stored_names(fixture: &Fixture, file: Uuid) -> [Option<String>; 2] {
    let query = Query::select()
        .columns([Alias::new("file_name"), Alias::new("proposal_name")])
        .from(Alias::new("space_agent_file"))
        .and_where(Expr::col(Alias::new("id")).eq(file))
        .to_owned();
    let row = fixture.database.query_one(&query).await.unwrap().unwrap();
    ["file_name", "proposal_name"].map(|column| row.try_get("", column).unwrap())
}

#[tokio::test]
async fn decline_locks_attachment_parent_then_version_before_cleanup() {
    with_postgres(verify_removal_lock_order).await;
}

async fn verify_removal_lock_order(fixture: &Fixture) {
    fixture.space().await;
    let entry = create(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Summary",
        "Details",
    )
    .await
    .unwrap();
    let contributor = person(fixture, "editor").await.unwrap();
    member(fixture, "editor", SpaceRole::Contributor)
        .await
        .unwrap();
    let attachment = attach(fixture, contributor, (&entry.id, 1)).await;
    let KnowledgeWriteOutcome::Proposed(request) = attachment.outcome else {
        panic!("expected a proposal");
    };
    let file_id = attachment
        .file
        .as_ref()
        .unwrap()
        .id
        .parse::<Uuid>()
        .unwrap();
    let parent = fixture.database.begin().await.unwrap();
    let version = fixture.database.begin().await.unwrap();
    lock_attachment_row(&parent, "space_agent_file", "id", file_id).await;
    lock_attachment_row(&version, "space_agent_file_version", "file_id", file_id).await;
    let decline = decline_attachment(fixture, &request.person_request.details.proposals[0]);
    tokio::pin!(decline);
    for (table, lock) in [
        ("space_agent_file", parent),
        ("space_agent_file_version", version),
    ] {
        let select = format!("SELECT \"{table}\".\"id\",");
        tokio::select! {
            result = &mut decline => panic!("decline finished while {table} was locked: {result:?}"),
            waiting = wait_for_database_lock_waiters(&fixture.database, 1, |queries| {
                queries[0].starts_with(&select)
            }) => waiting.unwrap(),
        }
        lock.commit().await.unwrap();
    }
    decline.await.unwrap();
}

async fn lock_attachment_row(tx: &DatabaseTransaction, table: &str, column: &str, file_id: Uuid) {
    let row = Query::select()
        .column(Alias::new("id"))
        .from(Alias::new(table))
        .and_where(Expr::col(Alias::new(column)).eq(file_id))
        .lock(LockType::Update)
        .to_owned();
    assert!(tx.query_one(&row).await.unwrap().is_some());
}

async fn decline_attachment(
    fixture: &Fixture,
    child: &KnowledgeProposal,
) -> Result<(), PersonRequestError> {
    fixture
        .state
        .run_write(async |write| {
            let answer = PersonRequestRejection::new(
                child.hash.clone(),
                None,
                None,
                Some("Replaced by the updated guide.".to_owned()),
            )?;
            reject_person_request(write, &fixture.person, SPACE, &child.id, answer).await?;
            Ok(())
        })
        .await
}

fn removal_key(owner: &Caller, entry: &str) -> KeyedWrite {
    let route = RouteCall::builder()
        .method("POST")
        .route("/knowledge/edit")
        .tenant_id(owner.tenant_id.parse::<Uuid>().unwrap())
        .object_ids(vec![entry.parse::<Uuid>().unwrap()])
        .build();
    KeyedWrite::builder()
        .caller(IdempotencyCaller::Account(owner.person_id.parse().unwrap()))
        .key(IdempotencyKey::parse_any(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY).unwrap())
        .digest(RequestDigest::route_only(&route).unwrap())
        .call(route)
        .received_at(SystemTime::now())
        .build()
}

async fn remove_files(
    fixture: &Fixture,
    call: WriteCall<'_>,
    target: VersionedKnowledgeTarget,
) -> anyhow::Result<Written<()>> {
    write_once(&fixture.state, call, async |write| {
        let changes = retain_no_files()?;
        change_knowledge_entry(write, &fixture.person, SPACE, target, changes).await?;
        Ok((
            (),
            RecordedOutcome::builder()
                .status(200_u16)
                .result_ids(Vec::new())
                .build(),
        ))
    })
    .await
}

fn retain_no_files() -> Result<KnowledgeChanges, lorebay_core::KnowledgeInputError> {
    KnowledgeChanges::edit_with_files(DisplayNameChange::Keep, None, None, Some(Vec::new()))
}

pub(super) async fn attach(
    fixture: &Fixture,
    caller: Caller,
    at: (&str, i64),
) -> lorebay_core::KnowledgeUpload {
    attach_using_streams(fixture, &fixture.streams, caller, at).await
}

pub(crate) async fn attach_using_streams(
    fixture: &Fixture,
    streams: &FileStreams,
    mut caller: Caller,
    (entry, version): (&str, i64),
) -> lorebay_core::KnowledgeUpload {
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    let target = KnowledgeTarget::from_reference(entry.to_owned()).unwrap();
    let input = AttachKnowledgeInput {
        target: VersionedKnowledgeTarget::new(target, version).unwrap(),
        name: AgentFileName::try_from("evidence.txt".to_owned()).unwrap(),
        size: 5,
    };
    let store = fixture
        .state
        .run_write(async |write| start_knowledge_file(write, streams, &caller, SPACE, input).await)
        .await
        .unwrap();
    let at = FileAt {
        space: &store.space_id,
        file: &store.file_id,
    };
    put_agent_file_part(
        &fixture.state,
        streams,
        &caller,
        StorePart {
            at: at.clone(),
            store: &store.id,
            offset: 0,
        },
        stream::iter([Ok(b"hello".to_vec().into())]).boxed(),
    )
    .await
    .unwrap();
    let report = prepare_agent_file_report(
        &fixture.state,
        streams,
        &caller,
        StoreReport {
            at: Some(at),
            store: &store.id,
            sent: 5,
        },
    )
    .await
    .unwrap();
    let CompletedUpload::Knowledge(upload) = complete_upload(&fixture.state, &caller, report)
        .await
        .unwrap()
    else {
        panic!("expected a Knowledge attachment");
    };
    *upload
}
