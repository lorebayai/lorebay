use crate::helpers;
use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileError, AgentFileName, AttachFindingInput, AttachedFindingFile, Caller,
    CompletedUpload, FileAt, FileDetailBody, FileGroupHeading, FileStreams, FindingFileCheck,
    GoalChanges, GoalCheckChange, GoalVerdict, LibraryState, NewFinding, PursuitTarget,
    SpaceFileFilters, SpaceRole, StorePart, StoreReport, change_goal, complete_upload, get_goal,
    list_space_files, prepare_agent_file_report, put_agent_file_part, read_agent_file_content,
    read_space_file_detail, remove_file, space_storage_in, start_finding_file, tenant_storage_in,
};

use super::findings::{pass_fail, start, team};
use super::pursuit::assert_refused;
use super::{Fixture, SPACE, databases, member};
use crate::agent_file_stores::support::blob_streams;
use crate::helpers::{TestCallerResolver, org_member, page, wait_for_events};
use sea_orm::TransactionTrait;

async fn storage_totals(
    db: &sea_orm::DatabaseConnection,
    tenant_id: &str,
    space_id: &str,
) -> (u64, u64) {
    let tx = db.begin().await.unwrap();
    let space = space_storage_in(&tx, tenant_id, space_id).await.unwrap();
    let tenant = tenant_storage_in(&tx, tenant_id).await.unwrap();
    tx.commit().await.unwrap();
    (space.held_bytes, tenant.totals.held_bytes)
}

fn signed_in(caller: &Caller) -> Caller {
    let mut caller = caller.clone();
    caller.person_sign_in_id = Some(uuid::Uuid::now_v7().to_string());
    caller
}

fn attach_input(name: &str, size: u64, wording_version: i64) -> AttachFindingInput {
    AttachFindingInput {
        finding: NewFinding {
            verdict: Some(GoalVerdict::Pass),
            wording_version: Some(wording_version),
            ..NewFinding::default()
        },
        file: AttachedFindingFile {
            name: AgentFileName::try_from(name.to_owned()).unwrap(),
            size,
        },
    }
}

async fn start_check_store(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    check: &str,
    attach: AttachFindingInput,
) -> Result<lorebay_core::AgentFileStore, lorebay_core::GoalError> {
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    state
        .run_write(async |write| {
            start_finding_file(
                write,
                streams,
                caller,
                FindingFileCheck { target, check },
                attach.clone(),
            )
            .await
        })
        .await
}

async fn attach_and_commit(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    (check, name, bytes): (&str, &str, Vec<u8>),
    wording_version: i64,
) -> (lorebay_core::AgentFileStore, lorebay_core::RecordedFinding) {
    let size = bytes.len() as u64;
    let attach = attach_input(name, size, wording_version);
    let store = start_check_store(state, streams, caller, check, attach)
        .await
        .unwrap();
    let at = FileAt {
        space: &store.space_id,
        file: &store.file_id,
    };
    put_part(state, streams, caller, (&at, &store.id), bytes)
        .await
        .unwrap();
    let report = StoreReport {
        at: Some(at),
        store: &store.id,
        sent: size,
    };
    let prepared = prepare_agent_file_report(state, streams, caller, report)
        .await
        .unwrap();
    let completed = complete_upload(state, caller, prepared).await.unwrap();
    let finding = match completed {
        CompletedUpload::Finding(finding) => Some(*finding),
        CompletedUpload::Task(_) | CompletedUpload::Knowledge(_) | CompletedUpload::Staged(_) => {
            None
        }
    }
    .unwrap();
    (store, finding)
}

async fn put_part(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    (at, store_id): (&FileAt<'_>, &str),
    bytes: Vec<u8>,
) -> Result<(), AgentFileError> {
    let part = StorePart {
        at: at.clone(),
        store: store_id,
        offset: 0,
    };
    put_agent_file_part(
        state,
        streams,
        caller,
        part,
        stream::iter([Ok(bytes.into())]).boxed(),
    )
    .await
    .map(|_| ())
}

async fn with_streams(f: &Fixture, run: impl AsyncFn(&FileStreams)) {
    let (streams, _dir, _service) = blob_streams(&f.runtime, "local").await;
    run(&streams).await;
}

fn evidence_file(finding: &lorebay_core::RecordedFinding) -> &lorebay_core::GoalEvidenceFile {
    finding
        .finding
        .evidence
        .as_ref()
        .unwrap()
        .file
        .as_ref()
        .unwrap()
}

async fn assert_attached_to_check(state: &LibraryState, reader: &Caller, file_key: &str) {
    let at = FileAt {
        space: SPACE,
        file: file_key,
    };
    let body = read_space_file_detail(state, reader, at, None)
        .await
        .unwrap();
    let detail = match body {
        FileDetailBody::Live(detail) => Some(detail),
        _ => None,
    }
    .unwrap();
    assert!(detail.task.is_none());
    let attached = detail.attached_to.unwrap();
    assert_eq!(attached.goal.unwrap().key, "G-1");
    assert_eq!(attached.check.unwrap().key, "C-1");
    assert_eq!(attached.attached_by.name, "dana");
}

#[tokio::test]
async fn check_file_attach_sets_attached_to_and_numbers_after_removal() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        start(f, &t, vec![pass_fail("Sign-off attached")]).await;
        with_streams(f, async |streams| {
            let (first, finding) = attach_and_commit(
                &t.state,
                streams,
                &dana,
                ("C-1", "sign-off.txt", b"hello".to_vec()),
                1,
            )
            .await;
            assert_eq!(finding.check.state, "passed");
            let file_ev = evidence_file(&finding);
            assert_eq!(file_ev.name, "sign-off.txt");
            assert!(file_ev.short_link.is_some());
            assert!(file_ev.removed.is_none());
            assert_attached_to_check(&t.state, &t.ana, &first.key).await;
            let at = FileAt {
                space: SPACE,
                file: &first.key,
            };
            let removed = t
                .state
                .run_write(async |write| remove_file(write, &t.dana, at.clone(), true).await)
                .await
                .unwrap();
            assert!(
                removed.tombstone.contains("removed by dana"),
                "{}",
                removed.tombstone
            );
            let (_second, second_finding) = attach_and_commit(
                &t.state,
                streams,
                &dana,
                ("C-1", "sign-off.txt", b"world".to_vec()),
                1,
            )
            .await;
            assert_eq!(evidence_file(&second_finding).name, "sign-off-2.txt");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn list_space_files_groups_check_file_under_its_check() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        start(f, &t, vec![pass_fail("Sign-off attached")]).await;
        with_streams(f, async |streams| {
            let file = ("C-1", "sign-off.txt", b"hello".to_vec());
            attach_and_commit(&t.state, streams, &dana, file, 1).await;
            let filters = SpaceFileFilters::default();
            let listed = list_space_files(&t.state, &t.ana, SPACE, page(), filters)
                .await
                .unwrap();
            let FileGroupHeading::Check { check, .. } = &listed.items[0].heading else {
                panic!("expected a check's group");
            };
            assert_eq!(check.key, "C-1");
            assert_eq!(listed.items[0].files[0].name, "sign-off.txt");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn read_space_file_detail_follows_check_address() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        start(f, &t, vec![pass_fail("Sign-off attached")]).await;
        with_streams(f, async |streams| {
            let file = ("C-1", "sign-off.txt", b"hello".to_vec());
            attach_and_commit(&t.state, streams, &dana, file, 1).await;
            let address = "goals/G-1/checks/C-1/files/sign-off.txt";
            assert_attached_to_check(&t.state, &t.ana, address).await;
        })
        .await;
    })
    .await;
}

async fn assert_outsider_denied(state: &LibraryState, outsider: &Caller, file_key: &str) {
    let at = FileAt {
        space: SPACE,
        file: file_key,
    };
    let read_err = read_space_file_detail(state, outsider, at.clone(), None)
        .await
        .unwrap_err();
    assert_eq!(read_err.code(), "space.not_found");
    let remove_err = state
        .run_write(async |write| remove_file(write, outsider, at.clone(), true).await)
        .await
        .unwrap_err();
    assert!(matches!(
        remove_err,
        AgentFileError::NotFound | AgentFileError::Access(_)
    ));
}

#[tokio::test]
async fn check_file_attach_refuses_viewer_agent_and_outsider() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        start(f, &t, vec![pass_fail("Evidence needed")]).await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let resolver = TestCallerResolver::default();
        let (outsider, _) = org_member(&f.state, &resolver, &f.person, "outside", &[]).await;
        with_streams(f, async |streams| {
            for (caller, code) in [
                (&viewer, "access.role_not_allowed"),
                (&t.quill, "validation.failed"),
            ] {
                let res = start_check_store(
                    &t.state,
                    streams,
                    caller,
                    "C-1",
                    attach_input("proof.txt", 4, 1),
                )
                .await;
                assert_refused(res, code, "");
            }
            let (store, _) = attach_and_commit(
                &t.state,
                streams,
                &dana,
                ("C-1", "proof.txt", b"data".to_vec()),
                1,
            )
            .await;
            assert_outsider_denied(&t.state, &outsider, &store.key).await;
        })
        .await;
    })
    .await;
}

async fn assert_hidden_before_report(state: &LibraryState, reader: &Caller, file_key: &str) {
    let goal = get_goal(state, reader, SPACE, "G-1", None).await.unwrap();
    assert!(goal.goal.terms.checks[0].findings.is_empty());
    let at = FileAt {
        space: SPACE,
        file: file_key,
    };
    assert!(
        read_space_file_detail(state, reader, at, None)
            .await
            .is_err()
    );
}

async fn revise_check_wording(state: &LibraryState, owner: &Caller, wording: &str) {
    let changes = GoalChanges {
        version: 1,
        checks: vec![GoalCheckChange {
            check: Some("C-1".into()),
            wording: Some(wording.into()),
            ..GoalCheckChange::default()
        }],
        ..GoalChanges::default()
    };
    state
        .run_write(async |write| change_goal(write, owner, SPACE, "G-1", changes.clone()).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn check_file_store_hidden_before_report_and_refuses_other_member_or_stale_wording() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        let ana = signed_in(&t.ana);
        start(f, &t, vec![pass_fail("Original wording")]).await;
        with_streams(f, async |streams| {
            let attach = attach_input("evidence.txt", 5, 1);
            let store = start_check_store(&t.state, streams, &dana, "C-1", attach)
                .await
                .unwrap();
            assert_hidden_before_report(&t.state, &t.ana, &store.key).await;
            let at = FileAt {
                space: &store.space_id,
                file: &store.file_id,
            };
            let part_err = put_part(&t.state, streams, &ana, (&at, &store.id), b"hello".to_vec())
                .await
                .unwrap_err();
            assert_eq!(part_err.code(), "agent_file.not_found");
            put_part(&t.state, streams, &dana, (&at, &store.id), b"hello".to_vec())
                .await
                .unwrap();
            revise_check_wording(&t.state, &f.person, "New wording").await;
            let report = StoreReport {
                at: Some(at),
                store: &store.id,
                sent: 5,
            };
            let err = prepare_agent_file_report(&t.state, streams, &dana, report)
                .await
                .unwrap_err();
            assert!(
                matches!(err, AgentFileError::GoalRefused { ref code, .. } if code == "goal.check_changed"),
                "{err:?}"
            );
            let g = get_goal(&t.state, &t.ana, SPACE, "G-1", None).await.unwrap();
            assert!(g.goal.terms.checks[0].findings.is_empty());
        })
        .await;
    })
    .await;
}

async fn assert_remove_frees_quota_and_blocks_bytes(
    (state, database, streams): (&LibraryState, &sea_orm::DatabaseConnection, &FileStreams),
    (owner, contributor): (&Caller, &Caller),
    store: &lorebay_core::AgentFileStore,
) {
    let (before_space, before_tenant) =
        storage_totals(database, &store.namespace_id, &store.space_id).await;
    assert!(before_space >= 4096);
    assert!(before_tenant >= 4096);
    let at = FileAt {
        space: SPACE,
        file: &store.key,
    };
    let denied = state
        .run_write(async |write| remove_file(write, contributor, at.clone(), true).await)
        .await
        .unwrap_err();
    assert_eq!(denied.code(), "access.role_not_allowed");
    let removed = state
        .run_write(async |write| remove_file(write, owner, at.clone(), true).await)
        .await
        .unwrap();
    assert!(removed.tombstone.contains("removed by"));
    let (after_space, after_tenant) =
        storage_totals(database, &store.namespace_id, &store.space_id).await;
    assert_eq!(after_space, before_space - 4096);
    assert_eq!(after_tenant, before_tenant - 4096);
    let read = lorebay_core::FileContentRead {
        space: SPACE,
        key: &store.key,
        range: None,
        version: None,
    };
    let bytes_err = read_agent_file_content(state, streams, contributor, read)
        .await
        .unwrap_err();
    assert_eq!(bytes_err.code(), "file.version_deleted");
    wait_for_events(database, 1, |event| event.kind == "file.removed")
        .await
        .unwrap();
}

#[tokio::test]
async fn check_file_remove_checks_role_frees_quota_at_once_and_blocks_bytes() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        start(f, &t, vec![pass_fail("Quota test")]).await;
        with_streams(f, async |streams| {
            let payload = vec![b'x'; 4096];
            let (store, _) =
                attach_and_commit(&t.state, streams, &dana, ("C-1", "report.bin", payload), 1)
                    .await;
            assert_remove_frees_quota_and_blocks_bytes(
                (&t.state, &f.database, streams),
                (&f.person, &t.ana),
                &store,
            )
            .await;
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn check_file_remove_refuses_archived_space() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        start(f, &t, vec![pass_fail("Archived remove test")]).await;
        with_streams(f, async |streams| {
            let (store, _) = attach_and_commit(
                &t.state,
                streams,
                &dana,
                ("C-1", "proof.txt", b"hello".to_vec()),
                1,
            )
            .await;
            helpers::archive_space_confirmed(&t.state, &f.person, SPACE)
                .await
                .unwrap();
            let at = FileAt {
                space: SPACE,
                file: &store.key,
            };
            let err = t
                .state
                .run_write(async |write| remove_file(write, &f.person, at.clone(), true).await)
                .await
                .unwrap_err();
            assert_eq!(err.code(), "space.archived");
        })
        .await;
    })
    .await;
}
