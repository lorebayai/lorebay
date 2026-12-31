use lorebay_core::{
    AgentFileError, Caller, FileAt, FileDetailBody, FileGroupHeading, KnowledgeEntry,
    KnowledgeWriteOutcome, SpaceFileFilters, SpaceRole, list_space_files, read_space,
    read_space_file_detail,
};

use super::{Fixture, SPACE, attach, create, member, person, with_postgres, with_sqlite};
use crate::helpers::page;
use crate::isolation::other_tenant;

#[tokio::test]
async fn list_space_files_groups_attached_file_under_its_entry() {
    with_sqlite(async |fixture, _| groups_under_entry(fixture).await).await;
    with_postgres(groups_under_entry).await;
}

async fn groups_under_entry(fixture: &Fixture) {
    let entry = guide(fixture).await;
    attach(fixture, fixture.person.clone(), (&entry.id, 1)).await;
    let listed = list_space_files(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        SpaceFileFilters::default(),
    )
    .await
    .unwrap();
    let FileGroupHeading::Entry { entry: heading } = &listed.items[0].heading else {
        panic!("expected an entry's group");
    };
    assert_eq!(heading.id.to_string(), entry.id);
    assert_eq!(listed.items[0].files[0].name, "evidence.txt");
}

#[tokio::test]
async fn list_space_files_omits_and_does_not_count_waiting_attachment() {
    with_sqlite(async |fixture, _| omits_waiting_file(fixture).await).await;
    with_postgres(omits_waiting_file).await;
}

async fn omits_waiting_file(fixture: &Fixture) {
    let entry = guide(fixture).await;
    let editor = contributor(fixture).await;
    attach(fixture, editor, (&entry.id, 1)).await;
    let listed = list_space_files(
        &fixture.state,
        &fixture.person,
        SPACE,
        page(),
        SpaceFileFilters::default(),
    )
    .await
    .unwrap();
    assert!(listed.items.is_empty());
    let space = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap();
    assert_eq!(space.counts.files, 0);
}

#[tokio::test]
async fn read_space_file_detail_follows_entry_address_only_within_its_organization() {
    with_sqlite(async |fixture, _| follows_entry_address(fixture).await).await;
    with_postgres(follows_entry_address).await;
}

async fn follows_entry_address(fixture: &Fixture) {
    let entry = guide(fixture).await;
    let attached = attach(fixture, fixture.person.clone(), (&entry.id, 1)).await;
    let address = format!("knowledge/{}/files/evidence.txt", entry.path);
    let read = read_address(fixture, &fixture.person, &address).await;
    assert_eq!(read.unwrap(), attached.file.unwrap().id);
    let outsider = other_tenant(fixture).await;
    let refused = read_address(fixture, &outsider, &address).await;
    assert!(matches!(refused, Err(AgentFileError::NotFound)));
}

#[tokio::test]
async fn read_space_file_detail_hides_proposal_address_from_viewer() {
    with_sqlite(async |fixture, _| hides_proposal_address(fixture).await).await;
    with_postgres(hides_proposal_address).await;
}

async fn hides_proposal_address(fixture: &Fixture) {
    let entry = guide(fixture).await;
    let editor = contributor(fixture).await;
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    let attached = attach(fixture, editor, (&entry.id, 1)).await;
    let KnowledgeWriteOutcome::Proposed(request) = attached.outcome else {
        panic!("expected a proposal");
    };
    let key = request.person_request.details.key.unwrap();
    let address = format!(
        "knowledge/{}/proposals/{key}/files/evidence.txt",
        entry.path
    );
    let read = read_address(fixture, &fixture.person, &address).await;
    assert_eq!(read.unwrap(), attached.file.unwrap().id);
    let refused = read_address(fixture, &viewer, &address).await;
    assert!(matches!(refused, Err(AgentFileError::NotFound)));
}

#[tokio::test]
async fn read_space_file_detail_follows_attached_file_address_written_with_ids() {
    with_sqlite(async |fixture, _| follows_id_addresses(fixture).await).await;
    with_postgres(follows_id_addresses).await;
}

async fn follows_id_addresses(fixture: &Fixture) {
    let entry = guide(fixture).await;
    let editor = contributor(fixture).await;
    let kept = attach(fixture, fixture.person.clone(), (&entry.id, 1)).await;
    let waiting = attach(fixture, editor, (&entry.id, 2)).await;
    let KnowledgeWriteOutcome::Proposed(request) = waiting.outcome else {
        panic!("expected a proposal");
    };
    let by_id = format!("knowledge/{}/files/evidence.txt", entry.id);
    let read = read_address(fixture, &fixture.person, &by_id).await;
    assert_eq!(read.unwrap(), kept.file.unwrap().id);
    let request = request.person_request.details.id;
    let by_request = format!(
        "knowledge/{}/proposals/{request}/files/evidence.txt",
        entry.path
    );
    let read = read_address(fixture, &fixture.person, &by_request).await;
    assert_eq!(read.unwrap(), waiting.file.unwrap().id);
}

async fn guide(fixture: &Fixture) -> KnowledgeEntry {
    fixture.space().await;
    create(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Summary",
        "Details",
    )
    .await
    .unwrap()
}

async fn contributor(fixture: &Fixture) -> Caller {
    let editor = person(fixture, "editor").await.unwrap();
    member(fixture, "editor", SpaceRole::Contributor)
        .await
        .unwrap();
    editor
}

/// The ID of the file at the address.
async fn read_address(
    fixture: &Fixture,
    caller: &Caller,
    address: &str,
) -> Result<String, AgentFileError> {
    let at = FileAt {
        space: SPACE,
        file: address,
    };
    let body = read_space_file_detail(&fixture.state, caller, at, None).await?;
    let FileDetailBody::Live(detail) = body else {
        panic!("expected a live file");
    };
    Ok(detail.file.file.id)
}
