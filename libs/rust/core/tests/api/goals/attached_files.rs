use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileError, AgentFileName, AttachFindingInput, AttachedFindingFile, Caller,
    CompletedUpload, FileAt, FileDetailBody, FileStreams, GoalChanges, GoalCheckChange,
    GoalVerdict, LibraryState, NewFinding, PursuitTarget, SpaceRole, StorePart, StoreReport,
    change_goal, complete_upload, get_goal, prepare_agent_file_report, put_agent_file_part,
    read_agent_file_content, read_space_file_detail, remove_file, space_storage_in,
    start_finding_file, tenant_storage_in,
};

use super::findings::{pass_fail, start, team};
use super::pursuit::assert_refused;
use super::{Fixture, SPACE, databases, member};
use crate::agent_file_stores::support::blob_streams;
use crate::helpers::{TestCallerResolver, org_member, wait_for_events};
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

async fn attach_and_commit(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    (check, name, bytes): (&str, &str, Vec<u8>),
    wording_version: i64,
) -> (lorebay_core::AgentFileStore, lorebay_core::RecordedFinding) {
    let size = bytes.len() as u64;
    let attach = AttachFindingInput {
        finding: NewFinding {
            verdict: Some(GoalVerdict::Pass),
            wording_version: Some(wording_version),
            ..NewFinding::default()
        },
        file: AttachedFindingFile {
            name: AgentFileName::try_from(name.to_owned()).unwrap(),
            size,
        },
    };
    let store = state
        .run_write(async |write| {
            start_finding_file(
                write,
                streams,
                caller,
                PursuitTarget {
                    path_space: Some(SPACE),
                    goal_id: "G-1",
                },
                check,
                attach.clone(),
            )
            .await
        })
        .await
        .unwrap();
    let at = FileAt {
        space: &store.space_id,
        file: &store.file_id,
    };
    put_agent_file_part(
        state,
        streams,
        caller,
        StorePart {
            at: at.clone(),
            store: &store.id,
            offset: 0,
        },
        stream::iter([Ok(bytes.into())]).boxed(),
    )
    .await
    .unwrap();
    let prepared = prepare_agent_file_report(
        state,
        streams,
        caller,
        StoreReport {
            at: Some(at),
            store: &store.id,
            sent: size,
        },
    )
    .await
    .unwrap();
    let CompletedUpload::Finding(finding) = complete_upload(state, caller, prepared).await.unwrap()
    else {
        panic!("expected finding commit");
    };
    (store, *finding)
}

async fn with_streams(f: &Fixture, run: impl AsyncFn(&FileStreams)) {
    let (streams, _dir, _service) = blob_streams(&f.runtime, "local").await;
    run(&streams).await;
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
            let file_ev = finding
                .finding
                .evidence
                .as_ref()
                .unwrap()
                .file
                .as_ref()
                .unwrap();
            assert_eq!(file_ev.name, "sign-off.txt");
            assert!(file_ev.short_link.is_some());
            assert!(file_ev.removed.is_none());

            let FileDetailBody::Live(detail) = read_space_file_detail(
                &t.state,
                &t.ana,
                FileAt {
                    space: SPACE,
                    file: &first.key,
                },
                None,
            )
            .await
            .unwrap() else {
                panic!("expected live detail");
            };
            assert!(detail.task.is_none());
            let attached = detail.attached_to.expect("expected attached_to");
            assert_eq!(attached.goal.key, "G-1");
            assert_eq!(attached.check.key, "C-1");
            assert_eq!(attached.attached_by.name, "dana");

            // Remove the first file; second with same name still gets -2.
            let removed = t
                .state
                .run_write(async |write| {
                    remove_file(
                        write,
                        &t.dana,
                        FileAt {
                            space: SPACE,
                            file: &first.key,
                        },
                        true,
                    )
                    .await
                })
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
            let second_name = second_finding
                .finding
                .evidence
                .as_ref()
                .unwrap()
                .file
                .as_ref()
                .unwrap()
                .name
                .as_str();
            assert_eq!(second_name, "sign-off-2.txt");
        })
        .await;
    })
    .await;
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
            let attach = || AttachFindingInput {
                finding: NewFinding {
                    verdict: Some(GoalVerdict::Pass),
                    wording_version: Some(1),
                    ..NewFinding::default()
                },
                file: AttachedFindingFile {
                    name: AgentFileName::try_from("proof.txt".to_owned()).unwrap(),
                    size: 4,
                },
            };
            let target = PursuitTarget {
                path_space: Some(SPACE),
                goal_id: "G-1",
            };
            for (caller, code) in [
                (&viewer, "access.role_not_allowed"),
                (&t.quill, "validation.failed"),
            ] {
                let res = t
                    .state
                    .run_write(async |write| {
                        start_finding_file(write, streams, caller, target, "C-1", attach()).await
                    })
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
            let read_err = read_space_file_detail(
                &t.state,
                &outsider,
                FileAt {
                    space: SPACE,
                    file: &store.key,
                },
                None,
            )
            .await
            .unwrap_err();
            assert_eq!(read_err.code(), "space.not_found");
            let remove_err = t
                .state
                .run_write(async |write| {
                    remove_file(
                        write,
                        &outsider,
                        FileAt {
                            space: SPACE,
                            file: &store.key,
                        },
                        true,
                    )
                    .await
                })
                .await
                .unwrap_err();
            assert!(matches!(
                remove_err,
                AgentFileError::NotFound | AgentFileError::Access(_)
            ));
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn check_file_store_hidden_before_report_and_refuses_other_member_or_stale_wording() {
    databases(async |f| {
        let t = team(f).await;
        let dana = signed_in(&t.dana);
        let ana = signed_in(&t.ana);
        start(f, &t, vec![pass_fail("Original wording")]).await;
        with_streams(f, async |streams| {
            let attach = AttachFindingInput {
                finding: NewFinding {
                    verdict: Some(GoalVerdict::Pass),
                    wording_version: Some(1),
                    ..NewFinding::default()
                },
                file: AttachedFindingFile {
                    name: AgentFileName::try_from("evidence.txt".to_owned()).unwrap(),
                    size: 5,
                },
            };
            let store = t
                .state
                .run_write(async |write| {
                    start_finding_file(
                        write,
                        streams,
                        &dana,
                        PursuitTarget {
                            path_space: Some(SPACE),
                            goal_id: "G-1",
                        },
                        "C-1",
                        attach,
                    )
                    .await
                })
                .await
                .unwrap();
            // Before report: no finding and file not readable.
            let g = get_goal(&t.state, &t.ana, SPACE, "G-1", None).await.unwrap();
            assert!(g.goal.terms.checks[0].findings.is_empty());
            assert!(
                read_space_file_detail(
                    &t.state,
                    &t.ana,
                    FileAt {
                        space: SPACE,
                        file: &store.key,
                    },
                    None,
                )
                .await
                .is_err()
            );
            let at = FileAt {
                space: &store.space_id,
                file: &store.file_id,
            };
            // Other member cannot send parts to Dana's store.
            let part_err = put_agent_file_part(
                &t.state,
                streams,
                &ana,
                StorePart {
                    at: at.clone(),
                    store: &store.id,
                    offset: 0,
                },
                stream::iter([Ok(b"hello".to_vec().into())]).boxed(),
            )
            .await
            .unwrap_err();
            assert_eq!(part_err.code(), "agent_file.not_found");

            put_agent_file_part(
                &t.state,
                streams,
                &dana,
                StorePart {
                    at: at.clone(),
                    store: &store.id,
                    offset: 0,
                },
                stream::iter([Ok(b"hello".to_vec().into())]).boxed(),
            )
            .await
            .unwrap();
            // Change wording between start and report -> goal.check_changed, no finding.
            let changes = GoalChanges {
                version: 1,
                checks: vec![GoalCheckChange {
                    check: Some("C-1".into()),
                    wording: Some("New wording".into()),
                    ..GoalCheckChange::default()
                }],
                ..GoalChanges::default()
            };
            t.state
                .run_write(async |write| change_goal(write, &f.person, SPACE, "G-1", changes).await)
                .await
                .unwrap();
            let err = prepare_agent_file_report(
                &t.state,
                streams,
                &dana,
                StoreReport {
                    at: Some(at),
                    store: &store.id,
                    sent: 5,
                },
            )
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
            let (before_space, before_tenant) =
                storage_totals(&f.database, &store.namespace_id, &store.space_id).await;
            assert!(before_space >= 4096);
            assert!(before_tenant >= 4096);

            // Another Contributor cannot remove Dana's file.
            let denied = t
                .state
                .run_write(async |write| {
                    remove_file(
                        write,
                        &t.ana,
                        FileAt {
                            space: SPACE,
                            file: &store.key,
                        },
                        true,
                    )
                    .await
                })
                .await
                .unwrap_err();
            assert_eq!(denied.code(), "access.role_not_allowed");

            // Space Owner (lead) can remove it.
            let removed = t
                .state
                .run_write(async |write| {
                    remove_file(
                        write,
                        &f.person,
                        FileAt {
                            space: SPACE,
                            file: &store.key,
                        },
                        true,
                    )
                    .await
                })
                .await
                .unwrap();
            assert!(removed.tombstone.contains("removed by"));

            // Quota drops IMMEDIATELY after DELETE (before purge runs).
            let (after_space, after_tenant) =
                storage_totals(&f.database, &store.namespace_id, &store.space_id).await;
            assert_eq!(after_space, before_space - 4096);
            assert_eq!(after_tenant, before_tenant - 4096);

            // Reading bytes answers file.version_deleted.
            let bytes_err = read_agent_file_content(
                &t.state,
                streams,
                &t.dana,
                lorebay_core::FileContentRead {
                    space: SPACE,
                    key: &store.key,
                    range: None,
                    version: None,
                },
            )
            .await
            .unwrap_err();
            assert_eq!(bytes_err.code(), "file.version_deleted");

            wait_for_events(&f.database, 1, |event| event.kind == "file.removed")
                .await
                .unwrap();
        })
        .await;
    })
    .await;
}
