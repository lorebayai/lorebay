use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    AgentFileError, Caller, FileAt, FileDetailBody, FileTrimStart, FileVersionDeletion,
    GoalVerdict, LibraryState, NewFinding, PageOptions, PersonRequestError, PersonRequestFilters,
    PersonRequestStatus, PursuitTarget, Settings, SpaceRole, TRIM_SURFACE, TrimPlan, TrimRun,
    WriteOperation, add_finding, add_pin, ask_control_operation, claim_file_trim,
    delete_file_version, list_person_requests, plan_file_trim, pursue_goal, read_file_trim,
    read_space, read_space_file_detail, set_goal, start_file_trim, step_file_trim,
};
use lorebay_http::PageSizes;
use sea_orm::DbBackend;
use serde_json::json;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::support::StoreFixture;
use crate::goals::input as goal_input;
use crate::helpers::{
    Fixture, Gates, Pause, Records, SPACE, archive_space_confirmed, browser,
    change_space_member_role, with_blob_stores,
};
use crate::isolation::other_tenant;
use crate::person_requests::control_changes::approve_as_read;
use crate::task_claims::StepClock;

fn state(f: &Fixture, mut gates: Gates) -> LibraryState {
    gates.surfaces.push(TRIM_SURFACE);
    gates.decision_pages.step_up = true;
    gates.personal_context_erasure = Some(f.personal_context_erasure.clone());
    f.state_with(gates)
}

fn lead(f: &Fixture) -> Caller {
    Caller {
        account_id: Some(Uuid::now_v7().to_string()),
        ..f.person.clone()
    }
}

async fn plan(state: &LibraryState, caller: &Caller) -> TrimPlan {
    state
        .run_write(async |write| plan_file_trim(write, caller, SPACE, "Old drafts").await)
        .await
        .unwrap()
}

async fn start(
    state: &LibraryState,
    caller: &Caller,
    plan: &TrimPlan,
) -> Result<TrimRun, AgentFileError> {
    state
        .run_write(async |write| {
            start_file_trim(
                write,
                caller,
                SPACE,
                FileTrimStart {
                    plan: plan.plan,
                    reason: "Old drafts".into(),
                    batch: state.settings().core.files.trim.batch,
                },
            )
            .await
        })
        .await
}

async fn run_status(state: &LibraryState, reader: &Caller) -> Result<TrimRun, AgentFileError> {
    read_file_trim(state, reader, SPACE)
        .await?
        .run
        .ok_or(AgentFileError::NotFound)
}

async fn version(state: &LibraryState, caller: &Caller, file: &str, number: i64) -> FileDetailBody {
    read_space_file_detail(state, caller, FileAt { space: SPACE, file }, Some(number))
        .await
        .unwrap()
}

async fn versions(store: &StoreFixture, name: &str, count: usize) -> lorebay_core::AgentFileStore {
    let task = store.fixture.task(name).await;
    let mut first = None;
    for _ in 0..count {
        let file = super::uploaded_named(store, &task, name, b"Draft").await;
        first.get_or_insert(file);
    }
    first.unwrap()
}

async fn evidence(state: &LibraryState, f: &Fixture, file: &str) {
    state
        .run_write(async |write| set_goal(write, &f.person, SPACE, goal_input()).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    state
        .run_write(async |write| pursue_goal(write, &f.agent, target).await)
        .await
        .unwrap();
    let finding = NewFinding {
        evidence: Some(format!("http://localhost/team/team/files/{file}?v=1")),
        wording_version: Some(1),
        verdict: Some(GoalVerdict::Pass),
        ..Default::default()
    };
    state
        .run_write(async |write| {
            add_finding(write, &f.person, target, "C-1", finding.clone()).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn trim_preview_counts_kept_versions_when_capped() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let mut settings = Settings::default();
        settings.files.trim.candidates = 1;
        let state = state(
            f,
            Gates {
                core: Some(settings),
                ..Default::default()
            },
        );
        let caller = lead(f);
        let held = versions(store, "pinned.bin", 2).await;
        versions(store, "draft.bin", 3).await;
        state
            .run_write(async |write| {
                add_pin(write, &caller, SPACE, (&held.key, Some(1)), None).await
            })
            .await
            .unwrap();
        let preview = state
            .run_write(async |write| plan_file_trim(write, &caller, SPACE, "").await)
            .await
            .unwrap();
        assert_eq!(
            (
                preview.versions,
                preview.newest,
                preview.protected,
                preview.more
            ),
            (1, 2, 1, true)
        );
    })
    .await;
}

#[tokio::test]
async fn trim_status_refuses_other_orgs_and_non_leads() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let state = state(f, Gates::default());
        let space = read_space(&state, &f.person, SPACE).await.unwrap();
        let outsider = other_tenant(f).await;
        let error = read_file_trim(&state, &outsider, &space.id)
            .await
            .unwrap_err();
        assert_eq!(error.code(), "space.not_found");
        let (member, _) = super::member(f, "contributor", &[SPACE]).await;
        assert!(matches!(
            read_file_trim(&state, &member, &space.id).await,
            Err(AgentFileError::TrimRoleRequired { .. })
        ));
        assert!(
            read_file_trim(&state, &f.person, &space.id)
                .await
                .unwrap()
                .run
                .is_none()
        );
    })
    .await;
}

#[tokio::test]
async fn trim_status_in_archived_spaces_is_owner_only() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let state = state(f, Gates::default());
        let (admin, _) = super::member(f, "admin", &[SPACE]).await;
        change_space_member_role(&state, &f.person, SPACE, "admin", SpaceRole::Admin)
            .await
            .unwrap();
        assert!(read_file_trim(&state, &admin, SPACE).await.is_ok());
        archive_space_confirmed(&state, &f.person, SPACE)
            .await
            .unwrap();
        let error = read_file_trim(&state, &admin, SPACE).await.unwrap_err();
        assert_eq!(error.code(), "space.archived");
        assert!(read_file_trim(&state, &f.person, SPACE).await.is_ok());
    })
    .await;
}

#[tokio::test]
async fn trim_keeps_version_held_after_plan() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let state = state(f, Gates::default());
        let caller = lead(f);
        let mut files = Vec::new();
        for name in ["pinned.bin", "evidence.bin", "current.bin", "free.bin"] {
            files.push(versions(store, name, 2).await);
        }
        let plan = plan(&state, &caller).await;
        assert_eq!(plan.versions, 4);
        state
            .run_write(async |write| {
                add_pin(write, &caller, SPACE, (&files[0].key, Some(1)), None).await
            })
            .await
            .unwrap();
        evidence(&state, f, &files[1].key).await;
        state
            .run_write(async |write| {
                delete_file_version(
                    write,
                    &caller,
                    FileAt {
                        space: SPACE,
                        file: &files[2].key,
                    },
                    FileVersionDeletion {
                        version: 2,
                        reason: "Wrong edition".into(),
                        confirm: true,
                        confirmation: None,
                    },
                )
                .await
            })
            .await
            .unwrap();
        let later = versions(store, "later.bin", 2).await;
        let run = start(&state, &caller, &plan).await.unwrap();
        let shown = run_status(&state, &caller).await.unwrap();
        assert_eq!((shown.id, shown.state.as_str()), (run.id, "done"));
        assert_eq!(
            (run.versions_deleted, run.versions_kept, run.state.as_str()),
            (1, 3, "done")
        );
        for file in files.iter().take(3).chain([&later]) {
            assert!(matches!(
                version(&state, &caller, &file.key, 1).await,
                FileDetailBody::Live(_)
            ));
        }
        let FileDetailBody::Erased(gone) = version(&state, &caller, &files[3].key, 1).await else {
            panic!("free version is live")
        };
        assert_eq!(gone.tombstone_values["reason"], "Old drafts");
    })
    .await;
}

#[tokio::test]
async fn trim_rejects_replaced_expired_and_foreign_plans() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let state = state(
            f,
            Gates {
                clock: Some(clock.clone()),
                ..Default::default()
            },
        );
        let caller = lead(f);
        versions(store, "draft.bin", 2).await;
        let old = plan(&state, &caller).await;
        let current = plan(&state, &caller).await;
        assert!(matches!(
            start(&state, &caller, &old).await,
            Err(AgentFileError::TrimPlanExpired)
        ));
        let (mut other, _) = super::member(f, "other", &[SPACE]).await;
        change_space_member_role(&f.state, &f.person, SPACE, "other", SpaceRole::Admin)
            .await
            .unwrap();
        other.account_id = Some(Uuid::now_v7().to_string());
        assert!(matches!(
            start(&state, &other, &current).await,
            Err(AgentFileError::NotFound)
        ));
        clock.advance(16 * 60);
        assert!(matches!(
            start(&state, &caller, &current).await,
            Err(AgentFileError::TrimPlanExpired)
        ));
        assert!(matches!(
            version(&state, &caller, "F-1", 1).await,
            FileDetailBody::Live(_)
        ));
    })
    .await;
}

#[tokio::test]
async fn trim_stops_on_refused_step() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let mut settings = Settings::default();
        settings.files.trim.batch = 1;
        let state = state(
            f,
            Gates {
                core: Some(settings),
                ..Default::default()
            },
        );
        let (mut caller, _) = super::member(f, "lead", &[SPACE]).await;
        caller.account_id = Some(Uuid::now_v7().to_string());
        change_space_member_role(&f.state, &f.person, SPACE, "lead", SpaceRole::Admin)
            .await
            .unwrap();
        let file = versions(store, "draft.bin", 4).await;
        let plan = plan(&state, &caller).await;
        let started = start(&state, &caller, &plan).await.unwrap();
        let shown = run_status(&state, &f.person).await.unwrap();
        assert_eq!((shown.id, shown.state.as_str()), (started.id, "running"));
        assert_eq!(
            (started.state.as_str(), started.versions_deleted),
            ("running", 1)
        );
        assert!(matches!(
            state
                .run_write(async |write| plan_file_trim(write, &f.person, SPACE, "Old").await)
                .await,
            Err(AgentFileError::TrimRunning { .. })
        ));
        change_space_member_role(&f.state, &f.person, SPACE, "lead", SpaceRole::Contributor)
            .await
            .unwrap();
        let mut claim = claim_file_trim(&state).await.unwrap().unwrap();
        assert!(!step_file_trim(&state, &mut claim).await.unwrap());
        change_space_member_role(&f.state, &f.person, SPACE, "lead", SpaceRole::Admin)
            .await
            .unwrap();
        let stopped = run_status(&state, &f.person).await.unwrap();
        assert_eq!(stopped.state, "stopped");
        assert_eq!(
            stopped.stop_code.as_deref(),
            Some("access.role_not_allowed")
        );
        assert_eq!(stopped.versions_deleted, 1);
        assert!(matches!(
            version(&state, &caller, &file.key, 1).await,
            FileDetailBody::Erased(_)
        ));
        assert!(matches!(
            version(&state, &caller, &file.key, 2).await,
            FileDetailBody::Live(_)
        ));
    })
    .await;
}

#[tokio::test]
async fn agent_trim_approval_keeps_lead_plan() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let records = Records::default();
        let state = state(f, Gates { records: Some(records.clone()), ..Default::default() });
        let caller = lead(f);
        versions(store, "draft.bin", 2).await;
        let own = plan(&state, &caller).await;
        let input: lorebay_core::AskControlOperation = serde_json::from_value(json!({"operation":"delete_file", "arguments":{"superseded":true, "reason":"Agent trim"}})).unwrap();
        let asked = state.run_write(async |write| ask_control_operation(write, &f.agent, Some(SPACE), input.clone()).await).await.unwrap();
        let request = &asked.request.details.id;
        let later = versions(store, "later.bin", 2).await;
        approve_as_read(&state, &browser(&caller), (request, None))
            .await
            .unwrap();
        let mut claim = claim_file_trim(&state).await.unwrap().unwrap();
        while step_file_trim(&state, &mut claim).await.unwrap() {}
        let deletions: Vec<_> = records.lock().unwrap().iter().flatten().filter(|record| record.operation == WriteOperation::DeleteFile).cloned().collect();
        assert_eq!(deletions.len(), 1);
        assert_eq!(deletions[0].metadata["request"], json!(request));
        assert_eq!(deletions[0].metadata["asked_by"], json!(f.agent.agent().unwrap()));
        assert_eq!(deletions[0].caller.as_ref().unwrap().person_id, caller.person_id);
        let own_run = start(&state, &caller, &own).await.unwrap();
        assert_eq!((own_run.versions_deleted, own_run.versions_kept), (0, 0));
        assert!(matches!(version(&state, &caller, &later.key, 1).await, FileDetailBody::Live(_)));
    }).await;
}

#[tokio::test]
async fn trim_resumes_after_crash() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        if f.database.get_database_backend() != DbBackend::Postgres {
            return;
        }
        f.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let mut settings = Settings::default();
        settings.files.trim.batch = 1;
        let gates = || Gates {
            clock: Some(clock.clone()),
            core: Some(settings.clone()),
            ..Default::default()
        };
        let state = state(f, gates());
        let caller = lead(f);
        versions(store, "draft.bin", 4).await;
        let plan = plan(&state, &caller).await;
        start(&state, &caller, &plan).await.unwrap();
        let mut claim = claim_file_trim(&state).await.unwrap().unwrap();
        let pause = Pause::default();
        let mut held_gates = gates();
        held_gates.before_commit = Some(pause.gate());
        let held = self::state(f, held_gates);
        let mut abandoned = claim.clone();
        let handle = tokio::spawn(async move { step_file_trim(&held, &mut abandoned).await });
        pause.reached().await;
        handle.abort();
        assert!(handle.await.unwrap_err().is_cancelled());
        clock.advance(22);
        let mut recovered = claim_file_trim(&state).await.unwrap().unwrap();
        assert!(!step_file_trim(&state, &mut claim).await.unwrap());
        let second = self::state(f, gates());
        let mut competing = recovered.clone();
        let (left, right) = tokio::join!(
            step_file_trim(&state, &mut recovered),
            step_file_trim(&second, &mut competing)
        );
        left.unwrap();
        right.unwrap();
        while step_file_trim(&state, &mut recovered).await.unwrap() {}
        let done = start(&state, &caller, &plan).await.unwrap();
        assert_eq!(
            (
                done.state.as_str(),
                done.versions_deleted,
                done.versions_kept
            ),
            ("done", 3, 0)
        );
    })
    .await;
}

#[tokio::test]
async fn trim_step_waits_for_concurrent_demotion() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        if f.database.get_database_backend() != DbBackend::Postgres {
            return;
        }
        f.space().await;
        let mut settings = Settings::default();
        settings.files.trim.batch = 1;
        let gates = |core, before_commit, report_pid| Gates {
            core,
            before_commit,
            report_pid,
            ..Default::default()
        };
        let state = state(f, gates(Some(settings.clone()), None, None));
        let (mut caller, _) = super::member(f, "lead", &[SPACE]).await;
        caller.account_id = Some(Uuid::now_v7().to_string());
        change_space_member_role(&f.state, &f.person, SPACE, "lead", SpaceRole::Admin)
            .await
            .unwrap();
        let file = versions(store, "draft.bin", 3).await;
        let plan = plan(&state, &caller).await;
        start(&state, &caller, &plan).await.unwrap();
        let mut claim = claim_file_trim(&state).await.unwrap().unwrap();
        let pause = Pause::default();
        let demoting = self::state(f, gates(None, Some(pause.gate()), None));
        let owner = f.person.clone();
        let demote = tokio::spawn(async move {
            change_space_member_role(&demoting, &owner, SPACE, "lead", SpaceRole::Contributor).await
        });
        pause.reached().await;
        let (pid_tx, mut pid_rx) = mpsc::unbounded_channel();
        let stepping = self::state(f, gates(Some(settings), None, Some(pid_tx)));
        let step = tokio::spawn(async move { step_file_trim(&stepping, &mut claim).await });
        f.wait_for_lock(pid_rx.recv().await.unwrap()).await;
        pause.release();
        demote.await.unwrap().unwrap();
        assert!(!step.await.unwrap().unwrap());
        change_space_member_role(&f.state, &f.person, SPACE, "lead", SpaceRole::Admin)
            .await
            .unwrap();
        let stopped = start(&state, &caller, &plan).await.unwrap();
        assert_eq!(
            stopped.stop_code.as_deref(),
            Some("access.role_not_allowed")
        );
        assert!(matches!(
            version(&state, &caller, &file.key, 2).await,
            FileDetailBody::Live(_)
        ));
    })
    .await;
}

#[tokio::test]
async fn pending_trim_approval_lists_while_another_trim_runs() {
    with_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let mut settings = Settings::default();
        settings.files.trim.batch = 1;
        let state = state(
            f,
            Gates {
                core: Some(settings),
                ..Default::default()
            },
        );
        let caller = lead(f);
        versions(store, "draft.bin", 3).await;
        let plan = plan(&state, &caller).await;
        let input: lorebay_core::AskControlOperation = serde_json::from_value(json!({
            "operation": "delete_file",
            "arguments": {"superseded": true, "reason": "Agent trim"}
        }))
        .unwrap();
        let asked = state
            .run_write(async |write| {
                ask_control_operation(write, &f.agent, Some(SPACE), input).await
            })
            .await
            .unwrap();
        let started = start(&state, &caller, &plan).await.unwrap();
        assert_eq!(started.state, "running");

        let filters = PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None).unwrap();
        let page = PageOptions::new(None, None, PageSizes::default()).unwrap();
        let listed = list_person_requests(&state, &caller, SPACE, page, filters)
            .await
            .unwrap();
        assert_eq!(listed.items.len(), 1);
        assert_eq!(listed.items[0].id, asked.request.details.id);
        assert!(listed.items[0].already_holds.is_none());

        let approval =
            approve_as_read(&state, &browser(&caller), (&asked.request.details.id, None)).await;
        assert!(matches!(
            approval,
            Err(PersonRequestError::AgentFile(
                AgentFileError::TrimRunning { .. }
            ))
        ));
    })
    .await;
}
