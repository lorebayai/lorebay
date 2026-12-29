use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileError, AgentFileName, AttachKnowledgeInput, AttachmentKind, Caller, CompletedUpload,
    FileAt, FileDetailBody, KnowledgeTarget, SpaceRole, StorePart, StoreReport,
    VersionedKnowledgeTarget, complete_upload, prepare_agent_file_report, put_agent_file_part,
    read_knowledge_entry, read_space_file_detail, start_knowledge_file,
};
use uuid::Uuid;

use super::{Fixture, SPACE, create, member, person, with_postgres, with_sqlite};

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
    let attached = attach(fixture, fixture.person.clone(), &entry.id).await;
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
    let upload = attach(fixture, editor, &entry.id).await;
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

async fn attach(
    fixture: &Fixture,
    mut caller: Caller,
    entry: &str,
) -> lorebay_core::KnowledgeUpload {
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    let streams = &fixture.streams;
    let target = KnowledgeTarget::from_reference(entry.to_owned()).unwrap();
    let input = AttachKnowledgeInput {
        target: VersionedKnowledgeTarget::new(target, 1).unwrap(),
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
