use futures_util::{StreamExt, TryStreamExt, stream};
use lorebay_core::{
    AgentFileError, AgentFileName, AgentFileStore, ApprovePersonRequestOutcome, Caller,
    CompleteUploadError, CompletedUpload, DisplayNameChange, FileAt, FileContentRead,
    KnowledgeChanges, KnowledgeError, KnowledgeInputError, KnowledgeProposalFilters,
    KnowledgeTarget, KnowledgeWriteOutcome, NewKnowledgeEntry, NewKnowledgeFile, SpaceRole,
    StorePart, StoreReport, VersionedKnowledgeTarget, approve_person_request, complete_upload,
    get_file_storage, list_knowledge_proposals, prepare_agent_file_report, put_agent_file_part,
    read_agent_file_content, read_knowledge_entry, start_knowledge_change, start_knowledge_create,
};
use uuid::Uuid;

use super::{Fixture, SPACE, attach, create, member, person, with_postgres, with_sqlite};
use crate::helpers::page;

#[tokio::test]
async fn edit_lands_text_kept_file_and_new_files_in_one_version() {
    with_sqlite(async |f, _| lands_edit(f).await).await;
    with_postgres(lands_edit).await;
}

async fn lands_edit(f: &Fixture) {
    let (caller, entry) = setup(f).await;
    let kept = attach(f, caller.clone(), (&entry, 1)).await.file.unwrap();
    let changes = KnowledgeChanges::edit_with_files(
        DisplayNameChange::Keep,
        None,
        Some("Updated text".into()),
        Some(vec![kept.id.parse().unwrap()]),
    )
    .unwrap();
    let stores = start(
        f,
        &caller,
        (&entry, 2),
        changes,
        &["first.txt", "second.txt"],
    )
    .await
    .unwrap();
    send(f, &caller, &stores[0], b"first").await;
    send(f, &caller, &stores[1], b"other").await;
    assert!(matches!(
        report(f, &caller, &stores[0]).await.unwrap(),
        CompletedUpload::Staged(_)
    ));
    let CompletedUpload::Knowledge(upload) = report(f, &caller, &stores[1]).await.unwrap() else {
        panic!("expected edit");
    };
    assert!(upload.file.is_none());
    let current = current(f, &entry).await;
    assert_eq!(current.version, Some(3));
    assert_eq!(current.content.as_deref(), Some("Updated text"));
    assert_eq!(current.files.len(), 3);
    assert!(
        current
            .files
            .iter()
            .any(|file| file.id.to_string() == kept.id)
    );
}

#[tokio::test]
async fn edit_lands_new_file_without_text_changes_keeping_existing_files() {
    with_sqlite(async |f, _| lands_file_only_edit(f).await).await;
    with_postgres(lands_file_only_edit).await;
}

async fn lands_file_only_edit(f: &Fixture) {
    let (caller, entry) = setup(f).await;
    let kept = attach(f, caller.clone(), (&entry, 1)).await.file.unwrap();
    let changes = KnowledgeChanges::edit_with_files(
        DisplayNameChange::Keep,
        None,
        None,
        Some(vec![kept.id.parse().unwrap()]),
    )
    .unwrap();
    let stores = start(f, &caller, (&entry, 2), changes, &["added.txt"])
        .await
        .unwrap();
    send(f, &caller, &stores[0], b"added").await;
    let CompletedUpload::Knowledge(upload) = report(f, &caller, &stores[0]).await.unwrap() else {
        panic!("expected edit");
    };
    assert!(upload.file.is_none());
    let current = current(f, &entry).await;
    assert_eq!(current.version, Some(3));
    assert_eq!(current.content.as_deref(), Some("Details"));
    assert_eq!(current.files.len(), 2);
    assert!(
        current
            .files
            .iter()
            .any(|file| file.id.to_string() == kept.id)
    );
    assert!(current.files.iter().any(|file| file.name == "added.txt"));
}

#[tokio::test]
async fn contributor_edit_proposes_both_files_with_caller_order_names() {
    with_sqlite(async |f, _| proposes_files(f).await).await;
    with_postgres(proposes_files).await;
}

async fn proposes_files(f: &Fixture) {
    let (_, entry) = setup(f).await;
    let mut caller = person(f, "editor").await.unwrap();
    member(f, "editor", SpaceRole::Contributor).await.unwrap();
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    let stores = start(
        f,
        &caller,
        (&entry, 1),
        changes(),
        &["chart.txt", "chart.txt"],
    )
    .await
    .unwrap();
    send(f, &caller, &stores[0], b"first").await;
    send(f, &caller, &stores[1], b"other").await;
    report(f, &caller, &stores[0]).await.unwrap();
    let CompletedUpload::Knowledge(upload) = report(f, &caller, &stores[1]).await.unwrap() else {
        panic!("expected proposal");
    };
    assert!(upload.file.is_none());
    assert!(matches!(upload.outcome, KnowledgeWriteOutcome::Proposed(_)));
    let CompletedUpload::Knowledge(repeated) = report(f, &caller, &stores[0]).await.unwrap() else {
        panic!("expected proposal repeat");
    };
    assert!(repeated.file.is_none());
    assert!(matches!(
        repeated.outcome,
        KnowledgeWriteOutcome::Proposed(_)
    ));
    let pending = proposals(f).await;
    assert_eq!(pending.len(), 1);
    let after = pending[0].change.entry.as_ref().unwrap();
    assert_eq!(
        after
            .files
            .iter()
            .map(|file| file.name.as_str())
            .collect::<Vec<_>>(),
        ["chart.txt", "chart-2.txt"]
    );
    assert_eq!(bytes(f, &caller, &after.files[0].id).await, b"first");
    assert_eq!(current(f, &entry).await.version, Some(1));
}

#[tokio::test]
async fn secret_refusal_ends_all_edit_stores_without_landing_bytes() {
    with_sqlite(async |f, _| refuses_secret(f).await).await;
    with_postgres(refuses_secret).await;
}

async fn refuses_secret(f: &Fixture) {
    let (caller, entry) = setup(f).await;
    let before = used(f).await;
    let mut files = new_files(&["clean.txt", "secret.txt"]);
    files[1].size = b"password=secret12".len() as u64;
    let target = target(&entry, 1);
    let stores = f
        .state
        .run_write(async |w| {
            start_knowledge_change(w, &f.streams, &caller, SPACE, (target, changes(), files)).await
        })
        .await
        .unwrap();
    send(f, &caller, &stores[0], b"first").await;
    send(f, &caller, &stores[1], b"password=secret12").await;
    report(f, &caller, &stores[0]).await.unwrap();
    let error = report(f, &caller, &stores[1]).await.unwrap_err();
    assert!(matches!(
        error,
        CompleteUploadError::File(AgentFileError::SecretFound { .. })
    ));
    assert!(error.to_string().contains("secret.txt"), "{error}");
    assert_eq!(current(f, &entry).await.version, Some(1));
    assert!(proposals(f).await.is_empty());
    assert_eq!(used(f).await, before);
}

#[tokio::test]
async fn staged_edit_repeats_and_lands_in_caller_order() {
    with_sqlite(async |f, _| stages_in_order(f).await).await;
    with_postgres(stages_in_order).await;
}

async fn stages_in_order(f: &Fixture) {
    let (caller, entry) = setup(f).await;
    let before = used(f).await;
    let edits = KnowledgeChanges::edit_with_files(
        DisplayNameChange::Keep,
        None,
        Some("Revised\u{200b}".into()),
        Some(Vec::new()),
    )
    .unwrap();
    let stores = start(f, &caller, (&entry, 1), edits, &["chart.txt", "chart.txt"])
        .await
        .unwrap();
    send(f, &caller, &stores[0], b"first").await;
    send(f, &caller, &stores[1], b"other").await;
    for _ in 0..2 {
        let CompletedUpload::Staged(staged) = report(f, &caller, &stores[1]).await.unwrap() else {
            panic!("expected staged store");
        };
        assert_eq!(staged.id, stores[1].id);
        assert_eq!(staged.state, "open");
        assert_eq!(staged.received, staged.declared_size);
        assert_eq!(current(f, &entry).await.version, Some(1));
        assert_eq!(used(f).await, before);
    }
    let CompletedUpload::Knowledge(landed) = report(f, &caller, &stores[0]).await.unwrap() else {
        panic!("expected edit");
    };
    assert!(landed.file.is_none());
    let KnowledgeWriteOutcome::Direct(landed) = landed.outcome else {
        panic!("expected version");
    };
    assert!(!landed.removed.is_empty());
    let current = current(f, &entry).await;
    assert_eq!(current.version, Some(2));
    let first = current
        .files
        .iter()
        .find(|file| file.name == "chart.txt")
        .unwrap();
    assert_eq!(bytes(f, &caller, &first.id.to_string()).await, b"first");
    assert!(current.files.iter().any(|file| file.name == "chart-2.txt"));
    let CompletedUpload::Knowledge(repeated) = report(f, &caller, &stores[1]).await.unwrap() else {
        panic!("expected landed repeat");
    };
    assert!(repeated.file.is_none());
    let KnowledgeWriteOutcome::Direct(repeated) = repeated.outcome else {
        panic!("expected version");
    };
    assert_eq!(repeated.entry.version, Some(2));
    assert_eq!(repeated.removed, landed.removed);
}

#[tokio::test]
async fn changed_version_ends_staged_edit_and_sibling_reports() {
    with_sqlite(async |f, _| refuses_changed_version(f).await).await;
    with_postgres(refuses_changed_version).await;
}

async fn refuses_changed_version(f: &Fixture) {
    let (caller, entry) = setup(f).await;
    let before = used(f).await;
    let stores = start(f, &caller, (&entry, 1), changes(), &["one.txt", "two.txt"])
        .await
        .unwrap();
    send(f, &caller, &stores[0], b"first").await;
    send(f, &caller, &stores[1], b"other").await;
    report(f, &caller, &stores[0]).await.unwrap();
    let target = target(&entry, 1);
    f.state
        .run_write(async |write| {
            lorebay_core::change_knowledge_entry(write, &caller, SPACE, target, changes()).await
        })
        .await
        .unwrap();
    let error = report(f, &caller, &stores[1]).await.unwrap_err();
    assert!(matches!(
        error,
        CompleteUploadError::Knowledge(KnowledgeError::VersionChanged { .. })
    ));
    let error = report(f, &caller, &stores[0]).await.unwrap_err();
    assert!(
        matches!(error, CompleteUploadError::File(AgentFileError::GoalRefused { ref code, .. }) if code == "knowledge.version_changed")
    );
    assert_eq!(current(f, &entry).await.version, Some(2));
    assert_eq!(used(f).await, before);
}

#[tokio::test]
async fn edit_refuses_more_than_ten_new_files_before_reserving() {
    with_sqlite(async |f, _| refuses_count(f).await).await;
    with_postgres(refuses_count).await;
}

#[tokio::test]
async fn contributor_create_proposes_and_approves_files_in_one_proposal() {
    with_sqlite(async |f, _| proposes_create_with_files(f).await).await;
    with_postgres(proposes_create_with_files).await;
}

async fn proposes_create_with_files(f: &Fixture) {
    f.space().await;
    let mut caller = person(f, "editor").await.unwrap();
    member(f, "editor", SpaceRole::Contributor).await.unwrap();
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    let stores = start_create(f, &caller, &["chart.txt", "chart.txt"]).await;
    send(f, &caller, &stores[0], b"first").await;
    send(f, &caller, &stores[1], b"other").await;
    assert!(matches!(
        report(f, &caller, &stores[0]).await.unwrap(),
        CompletedUpload::Staged(_)
    ));
    let CompletedUpload::Knowledge(upload) = report(f, &caller, &stores[1]).await.unwrap() else {
        panic!("expected create proposal");
    };
    assert!(upload.file.is_none());
    assert!(matches!(upload.outcome, KnowledgeWriteOutcome::Proposed(_)));
    let pending = proposals(f).await;
    assert_eq!(pending.len(), 1);
    let after = pending[0].change.entry.as_ref().unwrap();
    let names: Vec<_> = after.files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["chart.txt", "chart-2.txt"]);
    approve_first_proposal(f, &pending[0]).await;
    let published = current(f, "Guide").await;
    assert_eq!(published.version, Some(1));
    assert_eq!(published.files.len(), 2);
    let first = published
        .files
        .iter()
        .find(|file| file.name == "chart.txt")
        .unwrap();
    assert_eq!(bytes(f, &f.person, &first.id.to_string()).await, b"first");
    assert!(
        published
            .files
            .iter()
            .any(|file| file.name == "chart-2.txt")
    );
}

async fn start_create(f: &Fixture, caller: &Caller, names: &[&str]) -> Vec<AgentFileStore> {
    let entry =
        NewKnowledgeEntry::new("Guide".into(), None, "Summary".into(), "Details".into()).unwrap();
    f.state
        .run_write(async |w| {
            start_knowledge_create(w, &f.streams, caller, SPACE, (entry, new_files(names))).await
        })
        .await
        .unwrap()
}

async fn approve_first_proposal(f: &Fixture, proposal: &lorebay_core::KnowledgeProposalReview) {
    let outcome = f
        .state
        .run_write(async |write| {
            approve_person_request(
                write,
                &f.person,
                SPACE,
                &proposal.id,
                (proposal.change.hash.clone(), None),
            )
            .await
        })
        .await
        .unwrap();
    assert!(matches!(
        outcome,
        ApprovePersonRequestOutcome::Done {
            applied: Some(_),
            ..
        }
    ));
}

#[tokio::test]
async fn secret_refusal_ends_create_stores_and_releases_path() {
    with_sqlite(async |f, _| refuses_create_secret(f).await).await;
    with_postgres(refuses_create_secret).await;
}

async fn refuses_create_secret(f: &Fixture) {
    f.space().await;
    let mut caller = f.person.clone();
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    let before = used(f).await;
    let mut files = new_files(&["secret.txt"]);
    files[0].size = b"password=secret12".len() as u64;
    let entry =
        NewKnowledgeEntry::new("Guide".into(), None, "Summary".into(), "Details".into()).unwrap();
    let stores = f
        .state
        .run_write(async |w| {
            start_knowledge_create(w, &f.streams, &caller, SPACE, (entry, files)).await
        })
        .await
        .unwrap();
    let hidden = read_knowledge_entry(
        &f.state,
        &f.person,
        SPACE,
        KnowledgeTarget::from_reference("Guide".to_owned()).unwrap(),
    )
    .await;
    assert!(matches!(hidden, Err(KnowledgeError::NotFound)));
    let clash = create(&f.state, &f.person, "Guide", "Summary", "Other").await;
    assert!(matches!(
        clash,
        Err(KnowledgeError::NameTaken { deleted: false })
    ));
    send(f, &caller, &stores[0], b"password=secret12").await;
    let error = report(f, &caller, &stores[0]).await.unwrap_err();
    assert!(matches!(
        error,
        CompleteUploadError::File(AgentFileError::SecretFound { .. })
    ));
    assert!(error.to_string().contains("secret.txt"), "{error}");
    let hidden = read_knowledge_entry(
        &f.state,
        &f.person,
        SPACE,
        KnowledgeTarget::from_reference("Guide".to_owned()).unwrap(),
    )
    .await;
    assert!(matches!(hidden, Err(KnowledgeError::NotFound)));
    assert!(proposals(f).await.is_empty());
    assert_eq!(used(f).await, before);
    let created = create(&f.state, &f.person, "Guide", "Summary", "Details")
        .await
        .unwrap();
    assert_eq!(created.version, Some(1));
}

async fn refuses_count(f: &Fixture) {
    let (caller, entry) = setup(f).await;
    let before = used(f).await;
    let error = start(f, &caller, (&entry, 1), changes(), &["file.txt"; 11])
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        CompleteUploadError::Knowledge(KnowledgeError::Input(KnowledgeInputError::TooManyFiles))
    ));
    assert_eq!(current(f, &entry).await.version, Some(1));
    assert_eq!(used(f).await, before);
}

async fn setup(f: &Fixture) -> (Caller, String) {
    f.space().await;
    let entry = create(&f.state, &f.person, "Guide", "Summary", "Details")
        .await
        .unwrap();
    let mut caller = f.person.clone();
    caller.person_sign_in_id = Some(Uuid::now_v7().to_string());
    (caller, entry.id)
}

fn target(entry: &str, version: i64) -> VersionedKnowledgeTarget {
    VersionedKnowledgeTarget::new(
        KnowledgeTarget::from_reference(entry.to_owned()).unwrap(),
        version,
    )
    .unwrap()
}

fn changes() -> KnowledgeChanges {
    KnowledgeChanges::edit_with_files(
        DisplayNameChange::Keep,
        None,
        Some("Revised".into()),
        Some(Vec::new()),
    )
    .unwrap()
}

fn new_files(names: &[&str]) -> Vec<NewKnowledgeFile> {
    names
        .iter()
        .map(|name| NewKnowledgeFile {
            name: AgentFileName::try_from((*name).to_owned()).unwrap(),
            size: 5,
        })
        .collect()
}

async fn start(
    f: &Fixture,
    caller: &Caller,
    (entry, version): (&str, i64),
    changes: KnowledgeChanges,
    names: &[&str],
) -> Result<Vec<AgentFileStore>, CompleteUploadError> {
    let target = target(entry, version);
    f.state
        .run_write(async |w| {
            start_knowledge_change(
                w,
                &f.streams,
                caller,
                SPACE,
                (target, changes, new_files(names)),
            )
            .await
        })
        .await
}

async fn send(f: &Fixture, caller: &Caller, store: &AgentFileStore, bytes: &[u8]) {
    put_agent_file_part(
        &f.state,
        &f.streams,
        caller,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &store.file_id,
            },
            store: &store.id,
            offset: 0,
        },
        stream::iter([Ok(bytes.to_vec().into())]).boxed(),
    )
    .await
    .unwrap();
}

async fn report(
    f: &Fixture,
    caller: &Caller,
    store: &AgentFileStore,
) -> Result<CompletedUpload, CompleteUploadError> {
    let prepared = prepare_agent_file_report(
        &f.state,
        &f.streams,
        caller,
        StoreReport {
            at: Some(FileAt {
                space: SPACE,
                file: &store.file_id,
            }),
            store: &store.id,
            sent: store.declared_size,
        },
    )
    .await?;
    complete_upload(&f.state, caller, prepared).await
}

async fn current(f: &Fixture, entry: &str) -> lorebay_core::KnowledgeEntry {
    read_knowledge_entry(
        &f.state,
        &f.person,
        SPACE,
        KnowledgeTarget::from_reference(entry.to_owned()).unwrap(),
    )
    .await
    .unwrap()
}

async fn used(f: &Fixture) -> u64 {
    get_file_storage(&f.state, &f.person, SPACE)
        .await
        .unwrap()
        .total
}

async fn proposals(f: &Fixture) -> Vec<lorebay_core::KnowledgeProposalReview> {
    list_knowledge_proposals(
        &f.state,
        &f.person,
        SPACE,
        page(),
        KnowledgeProposalFilters::new(None, None, None).unwrap(),
    )
    .await
    .unwrap()
    .page
    .items
    .into_iter()
    .flat_map(|group| group.proposals)
    .collect()
}

async fn bytes(f: &Fixture, caller: &Caller, id: &str) -> Vec<u8> {
    let content = read_agent_file_content(
        &f.state,
        &f.streams,
        caller,
        FileContentRead {
            space: SPACE,
            key: id,
            range: None,
            version: None,
        },
    )
    .await
    .unwrap();
    content
        .bytes
        .try_fold(Vec::new(), |mut bytes, chunk| async move {
            bytes.extend_from_slice(&chunk);
            Ok(bytes)
        })
        .await
        .unwrap()
}
