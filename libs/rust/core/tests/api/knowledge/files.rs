use std::sync::Arc;
use std::time::SystemTime;

use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileError, AgentFileName, AttachKnowledgeInput, AttachmentKind, CallTarget, Caller,
    CompletedUpload, DisplayNameChange, FileAt, FileDetailBody, KnowledgeChanges, KnowledgeTarget,
    KnowledgeWriteOutcome, PersonRequestContent, PersonRequestRejection, PersonRequestSource,
    RequestWords, SpaceRole, StorePart, StoreReport, VersionedKnowledgeTarget, WriteCall,
    WriteOperation, Written, change_knowledge_entry, complete_upload, prepare_agent_file_report,
    put_agent_file_part, read_knowledge_entry, read_person_request, read_space_file_detail,
    reject_person_request, start_knowledge_file, submit_person_request, write_once,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyKey, KeyedWrite, RecordedOutcome,
    RequestDigest, RouteCall,
};
use lorebay_storage::BlobStore;
use uuid::Uuid;

use super::{Fixture, SPACE, create, member, person, with_postgres, with_sqlite};
use crate::helpers::JournalingBlobStore;
use crate::person_requests::approve;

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
    let attached = attach(fixture, fixture.person.clone(), (&entry.id, 1)).await;
    let target = KnowledgeTarget::from_reference(entry.id.clone()).unwrap();
    let current = read_knowledge_entry(&fixture.state, &fixture.person, SPACE, target)
        .await
        .unwrap();
    assert_eq!(current.version, Some(2));
    assert_eq!(current.files[0].id.to_string(), attached.file.id);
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
        file: &upload.file.id,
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
    let refused = read_space_file_detail(&fixture.state, &viewer, at, None).await;
    assert!(matches!(refused, Err(AgentFileError::NotFound)));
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
    fixture
        .state
        .run_write(async |write| {
            let answer = PersonRequestRejection::new(
                child.hash.clone(),
                None,
                None,
                Some("Replaced by the updated guide.".to_owned()),
            )?;
            reject_person_request(write, owner, SPACE, &child.id, answer).await
        })
        .await
        .unwrap();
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
    let lines = &words.proposals[0].difference;
    assert_eq!(lines.len(), 1);
    assert!(lines[0].contains(&attachment.file.name));
    assert!(!lines[0].contains("]("));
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

async fn attach(
    fixture: &Fixture,
    mut caller: Caller,
    (entry, version): (&str, i64),
) -> lorebay_core::KnowledgeUpload {
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    let streams = &fixture.streams;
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
