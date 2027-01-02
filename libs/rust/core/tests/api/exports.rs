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
    AcceptTaskInput, AllowAll, AskApproval, AskQuestion, AskQuestionOption, Caller, CallerPolicy,
    CallerResolver, ConfirmGoalOutcome, CreatedTask, DecisionInput, DeclineReason,
    DeclineTaskInput, DisplayNameChange, Export, ExportError, ExportRead, ExportScope,
    ExportScopeKind, ExportState, FileStreams, FreshAsk, Goal, GoalDecline, GoalDrop,
    GoalHealthValue, GoalNotYetAnswer, GoalUpdateVerification, GoalVerdict, KnowledgeChanges,
    KnowledgeProposal, KnowledgeTarget, KnowledgeWriteOutcome, LibraryState, LinkAddress, LinkText,
    NewAgentFileLink, NewFinding, NewGoalBudget, NewGoalUpdate, NewKnowledgeEntry, NewPlanItem,
    NewPlanMilestone, NewPlanRevision, NewRound, NewRoundFinding, NewRoundFound, NewRoundUsed,
    NewTask, OrgRole, PersonDetails, PersonRequest, PersonRequestContent, PersonRequestFilters,
    PersonRequestRejection, PersonRequestSource, PersonRequestTarget, ProposedGoalChange,
    PursuitTarget, RequestAnswer, RequestDecline, RequestRead, RequestWords, ReturnTaskInput,
    ReviewTaskInput, ReviewerRef, SpaceRole, SpendInput, TaskDeclineReason, TaskEnding,
    TaskFailureInput, TaskFinishInput, TaskNote, TaskReason, TaskResultDraft, TaskResultInput,
    TaskTitle, TenantKind, TokenGrant, TokenIdentity, VerifiedAgentOutcome, VerifiedItemInput,
    VersionedKnowledgeTarget, accept_task, add_finding, add_goal_update, add_person, add_round,
    add_space_member, add_spend_report, answer_request, approve_person_request, ask_approval,
    ask_question, bind_goal, change_goal_health, change_knowledge_entry, change_lapsed_claims,
    claim_task, create_export_in, create_knowledge_entry, create_task, decline_goal,
    decline_request, decline_task, decode_task_id, delete_knowledge_entry,
    deliver_ordinary_arrivals, drop_goal, export_location_owners, export_purge_functions,
    finish_task, get_export, join_goal, leave_person, link_agent_file, list_person_requests,
    not_yet_goal, plan_task, propose_goal_change, pursue_goal, read_export_content,
    read_plan_revision, read_task, reject_person_request, release_goal, remove_person,
    remove_person_as, return_task, review_task, revise_plan, roll_back_knowledge_entry,
    savable_exports_in, set_goal, submit_person_requests, withdraw_person_request,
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
use lorebay_types::SystemClock;
use opentelemetry::metrics::MeterProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SimpleExpr};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};
use serde_json::{Value, json};
use tokio::time::{Duration, sleep, timeout};
use uuid::Uuid;
use zip::ZipArchive;

use super::helpers::RefuseRead;
use crate::agent_file_stores::uploaded_as;
use crate::goals::input as goal_input;
use crate::helpers::delete;
use crate::knowledge::{create as create_space_knowledge, files::attach_using_streams};
use crate::person_requests::writes::{member, person};

use super::agent_file_stores::support::{LostPart, StoreFixture, bytes, listing};
use super::agent_file_stores::{job_parts, run_jobs, run_jobs_with};
use super::helpers::{
    Fixture, Gates, Pause, SPACE, TIMEOUT, TestCallerResolver, browser, change_space_member_role,
    new_task, org_member, page, space_uuid, target, uid, with_blob_stores, with_local_blob_stores,
};
use super::isolation::other_tenant;
use super::knowledge::erase_proposal::erase_text;
use super::person_requests::backdate;
use super::person_requests::relays::{
    decision, decline, relay_approval, relay_state, take_back_approval, void,
};
use super::person_requests::verdict_relays::{relay_return, void_decision};
use crate::request_reads::RequestReadExt;
use crate::task_claims::StepClock;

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
async fn namespace_export_progress_excludes_waiting_knowledge_files() {
    with_local_blob_stores(assert_waiting_file_stays_out_of_export_progress).await;
}

async fn assert_waiting_file_stays_out_of_export_progress(store: &StoreFixture) {
    let admin = seed_waiting_file_export(store).await;
    let state = fresh_state(store, Gates::default());
    let pause = Pause::default();
    let streams = FileStreams {
        blobs: Arc::new(LostPart {
            inner: store.blobs.clone(),
            fail: AtomicBool::new(false),
            calls: AtomicUsize::new(0),
            aborts: AtomicUsize::new(0),
            erase_on_create: None,
            before_read: Some(pause.gate()),
        }),
        ..store.streams.clone()
    };
    let mut parts = job_parts(store, &state);
    parts.insert(streams);
    let jobs = run_jobs_with(store, parts, vec![core_job("core.build_exports")]).await;
    let export = start_export(&state, &admin, ExportScope::Namespace).await;
    let id = export.id.to_string();
    let read = ExportRead::Id(&id);
    if timeout(TIMEOUT, pause.reached()).await.is_err() {
        let status = get_export(&state, &admin, read).await.unwrap();
        panic!("export did not reach the task file: {status:?}");
    }
    let running = get_export(&state, &admin, read).await.unwrap();
    assert_eq!(running.progress.unwrap().total, 4);
    pause.release();
    wait_ready(&state, &admin, export.id).await;
    jobs.stop().await;
}

async fn seed_waiting_file_export(store: &StoreFixture) -> Caller {
    let fixture = &store.fixture;
    fixture.space().await;
    let task = fixture.task("Exported task").await;
    uploaded_as(
        store,
        (&fixture.agent, SPACE),
        &task,
        "exported.txt",
        b"Exported file",
    )
    .await;
    let entry = create_space_knowledge(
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
    let upload = attach_using_streams(fixture, &store.streams, contributor, (&entry.id, 1)).await;
    assert!(matches!(upload.outcome, KnowledgeWriteOutcome::Proposed(_)));
    let viewer = person(fixture, "viewer").await.unwrap();
    member(fixture, "viewer", SpaceRole::Viewer).await.unwrap();
    Caller {
        org_role: Some(OrgRole::Admin),
        ..browser(&viewer)
    }
}

#[tokio::test]
async fn space_export_keeps_goals() {
    with_local_blob_stores(async |store| {
        assert_exported_goals(store, ExportScope::Space(SPACE)).await;
    })
    .await;
}

#[tokio::test]
async fn namespace_export_keeps_goals() {
    with_local_blob_stores(async |store| {
        assert_exported_goals(store, ExportScope::Namespace).await;
    })
    .await;
}

#[tokio::test]
async fn space_export_keeps_goal_proposals_passing_and_update_pursuits() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::from(
            DateTime::parse_from_rfc3339("2026-12-01T12:00:00Z").unwrap(),
        )));
        let state = fresh_state(
            store,
            Gates {
                clock: Some(clock.clone()),
                ..Gates::default()
            },
        );
        let owner = Caller {
            org_role: Some(OrgRole::Admin),
            ..browser(&store.fixture.person)
        };
        let bob = export_goal_owner(&state, &owner).await;
        let goal = state
            .run_write(async |w| set_goal(w, &bob, SPACE, goal_input()).await)
            .await
            .unwrap();
        export_two_pursuits(&state, &store.fixture.agent, &goal.key, &clock).await;
        let verifier = store.fixture.agent_named(&owner, "Scout").await;
        let at = PursuitTarget {
            path_space: Some(SPACE),
            goal_id: &goal.key,
        };
        state
            .run_write(async |w| join_goal(w, &verifier, at).await)
            .await
            .unwrap();
        export_goal_proposals(&state, &store.fixture.agent, &bob, &goal.key).await;
        state
            .run_write(async |w| leave_person(w, &owner.tenant_id, &bob.person_id).await)
            .await
            .unwrap();

        let export = build_export(store, &state, &owner, ExportScope::Space(SPACE)).await;
        let content =
            read_export_content(&state, &store.streams, &owner, &export.id.to_string(), None)
                .await
                .unwrap();
        let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
        let data = zip_json(&mut zip, &format!("goals/{}.json", goal.key));
        let mut md = String::new();
        zip.by_name(&format!("goals/{}.md", goal.key))
            .unwrap()
            .read_to_string(&mut md)
            .unwrap();
        assert_export_goal_history(&data, &md, &bob);
        assert_export_goal_proposals(&data, &md, &bob);
    })
    .await;
}

async fn export_goal_owner(state: &LibraryState, owner: &Caller) -> Caller {
    let id = Uuid::now_v7().to_string();
    state
        .run_write(async |w| {
            add_person(
                w,
                &owner.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new("bob".into(), "Bob".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, owner, SPACE, "bob", SpaceRole::Owner)
        .await
        .unwrap();
    Caller {
        person_id: id,
        ..owner.clone()
    }
}

async fn export_two_pursuits(state: &LibraryState, agent: &Caller, key: &str, clock: &StepClock) {
    let at = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: key,
    };
    for number in 1..=2 {
        state
            .run_write(async |w| pursue_goal(w, agent, at).await)
            .await
            .unwrap();
        if number == 1 {
            state
                .run_write(async |w| bind_goal(w, agent, at, "Careful rollout").await)
                .await
                .unwrap();
        }
        let update = NewGoalUpdate {
            headline: Some(format!("Pursuit {number} progress")),
            health: Some(GoalHealthValue::OnTrack),
            ..NewGoalUpdate::default()
        };
        state
            .run_write(async |w| add_goal_update(w, agent, at, update).await)
            .await
            .unwrap();
        if number == 1 {
            state
                .run_write(async |w| release_goal(w, agent, at, "Replan the rollout").await)
                .await
                .unwrap();
            clock.advance(60);
        }
    }
}

async fn export_goal_proposals(state: &LibraryState, agent: &Caller, bob: &Caller, key: &str) {
    let at = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: key,
    };
    deliver_ordinary_arrivals(state, agent).await.unwrap();
    let input: ProposedGoalChange = serde_json::from_value(json!({
        "version": 1, "rationale": "Make the outcome measurable",
        "outcome": {"parts": [{"inferred": "A reviewed release reaches the team"}]},
        "checks": [{"kind": "judgment", "decider": bob.person_id,
            "wording": {"parts": [{"inferred": "Bob reviews the release"}]}}]
    }))
    .unwrap();
    let proposed = state
        .run_write(async |w| propose_goal_change(w, agent, at, input).await)
        .await
        .unwrap();
    let request = proposed.waiting[0].expect_full().request.key.clone();
    let decline = GoalDecline {
        from_step_up_page: false,
        request: Some(request),
        version: Some(1),
        reason: "Keep the original outcome".into(),
        quote: None,
    };
    state
        .run_write(async |w| decline_goal(w, bob, at, decline).await)
        .await
        .unwrap();
    deliver_ordinary_arrivals(state, agent).await.unwrap();
    let drop = serde_json::from_value(json!({"version": 1,
        "rationale": "The team has another launch", "drop": "Superseded by the new release"}))
    .unwrap();
    state
        .run_write(async |w| propose_goal_change(w, agent, at, drop).await)
        .await
        .unwrap();
}

fn assert_export_goal_history(data: &Value, md: &str, bob: &Caller) {
    let pursuits = data["pursuits"].as_array().unwrap();
    assert_ne!(pursuits[0]["id"], pursuits[1]["id"]);
    let updates = data["updates"].as_array().unwrap();
    assert_eq!(updates.len(), 2);
    for (update, pursuit) in updates.iter().zip(pursuits) {
        assert_eq!(update["pursuit_id"], pursuit["id"]);
        let started = DateTime::parse_from_rfc3339(pursuit["started_at"].as_str().unwrap())
            .unwrap()
            .to_rfc3339();
        let headline = update["headline"].as_str().unwrap();
        let after_heading = md.split(&format!("### {headline}\n\n")).nth(1).unwrap();
        assert!(
            after_heading
                .lines()
                .next()
                .unwrap()
                .ends_with(&format!("· Pursuit started {started}"))
        );
    }
    assert_eq!(data["goal"]["passed_from"], bob.person_id);
    assert_eq!(data["goal"]["passed_cause"], "person_left");
    assert!(data["goal"]["passed_at"].is_string());
    assert!(md.contains("Passed to alice from Bob · former member at "));
    assert!(md.contains("Bob · former member left the organization"));
    assert!(
        data["people"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == bob.person_id && p["former"] == true)
    );
    let bound = DateTime::parse_from_rfc3339(pursuits[0]["goal_mode_bound_at"].as_str().unwrap())
        .unwrap()
        .to_rfc3339();
    assert!(md.contains(&format!("Mode: Careful rollout · set at {bound}")));
    assert_eq!(data["verifiers"][0]["agent_name"], "Scout");
    assert!(
        md.split("## Verifiers")
            .nth(1)
            .unwrap()
            .contains("Scout (for alice)")
    );
}

fn assert_export_goal_proposals(data: &Value, md: &str, bob: &Caller) {
    let proposals = data["proposals"].as_array().unwrap();
    assert_eq!(proposals.len(), 2);
    let change = proposals
        .iter()
        .find(|p| p["status"] == "resolved")
        .unwrap();
    let version = &change["versions"][0];
    assert_eq!(version["rationale"], "Make the outcome measurable");
    assert_eq!(
        version["terms"]["outcome"]["parts"][0]["inferred"],
        "A reviewed release reaches the team"
    );
    assert!(
        version["terms"]
            .as_object()
            .unwrap()
            .get("made_by")
            .is_none()
    );
    assert!(
        version["terms"]
            .as_object()
            .unwrap()
            .get("version")
            .is_none()
    );
    let check = version["terms"]["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "judgment")
        .unwrap();
    assert_eq!(check["decider_id"], bob.person_id);
    let check_key = check["key"].as_str().unwrap();
    let drop = proposals.iter().find(|p| p["status"] == "pending").unwrap();
    assert_eq!(drop["versions"][0]["terms"], Value::Null);
    assert_eq!(
        drop["versions"][0]["drop_reason"],
        "Superseded by the new release"
    );
    let proposed = md.split("## Proposed changes").nth(1).unwrap();
    assert!(proposed.contains("Reason given: Make the outcome measurable"));
    assert!(proposed.contains("A reviewed release reaches the team"));
    assert!(proposed.contains(&format!("- {check_key} Bob reviews the release (Judgment)")));
    assert!(proposed.contains("Decider: Bob · former member"));
    assert!(proposed.contains("Proposed: drop the goal"));
    assert!(proposed.contains("Reason for dropping: Superseded by the new release"));
}

async fn assert_exported_goals(store: &StoreFixture, scope: ExportScope<'_>) {
    store.fixture.space().await;
    let state = fresh_state(store, Gates::default());
    let owner = Caller {
        org_role: Some(OrgRole::Admin),
        ..browser(&store.fixture.person)
    };
    let active = state
        .run_write(async |write| set_goal(write, &owner, SPACE, goal_input()).await)
        .await
        .unwrap();
    let task = record_goal_evidence(&state, &owner, &store.fixture.agent, &active).await;
    let released = create_released_goal(&state, &owner, &store.fixture.agent).await;
    let old = create_dropped_goal(&state, &owner, &store.fixture.agent).await;
    let standing = create_standing_goal(store, &owner, &store.fixture.agent).await;
    let export = build_export(store, &state, &owner, scope).await;
    let content = read_export_content(&state, &store.streams, &owner, &export.id.to_string(), None)
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    let items = manifest["spaces"][0]["goals"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    for (goal, expected_state, work) in [
        (&active, "active", Some(&task)),
        (&released, "active", None),
        (&old, "dropped", None),
        (&standing, "active", None),
    ] {
        let item = items
            .iter()
            .find(|item| item["id"] == goal.id.to_string())
            .unwrap();
        assert_goal_files(&mut zip, item, goal, expected_state, work);
    }
    assert_released_not_yet_request(&mut zip, &manifest, &released, &owner);
}

fn assert_released_not_yet_request(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    manifest: &Value,
    released: &Goal,
    owner: &Caller,
) {
    let requests = manifest["spaces"][0]["requests"].as_array().unwrap();
    let req = requests
        .iter()
        .map(|item| zip_json(zip, item["path"].as_str().unwrap()))
        .find(|data| {
            data["kind"] == "achievement"
                && data["title"]
                    .as_str()
                    .is_some_and(|title| title.contains(&released.key))
        })
        .unwrap();
    assert_eq!(req["decision"], "not_yet_goal");
    assert_eq!(req["resolution_text"], "Waiting on final sign-off");
    assert_eq!(req["decided_by"], owner.person_id);
}

async fn create_released_goal(state: &LibraryState, owner: &Caller, agent: &Caller) -> Goal {
    let mut input = goal_input();
    input.title = "Released launch plan".into();
    let released = state
        .run_write(async |write| set_goal(write, owner, SPACE, input).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &released.key,
    };
    state
        .run_write(async |write| pursue_goal(write, agent, target).await)
        .await
        .unwrap();
    let passing = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some("https://ci.example.com/runs/released".into()),
        wording_version: Some(released.terms.checks[0].wording_version),
        ..NewFinding::default()
    };
    state
        .run_write(async |write| add_finding(write, agent, target, "C-1", passing).await)
        .await
        .unwrap();
    let answer = GoalNotYetAnswer {
        from_step_up_page: false,
        request: None,
        revision: None,
        check: None,
        reason: "Waiting on final sign-off".into(),
        quote: None,
    };
    let decided = state
        .run_write(async |write| not_yet_goal(write, owner, target, answer).await)
        .await
        .unwrap();
    assert!(matches!(decided, ConfirmGoalOutcome::Done(_)));
    state
        .run_write(async |write| {
            release_goal(write, agent, target, "Handing off to another agent").await
        })
        .await
        .unwrap();
    released
}

async fn create_standing_goal(store: &StoreFixture, owner: &Caller, agent: &Caller) -> Goal {
    let clock = Arc::new(StepClock::at(SystemTime::from(
        DateTime::parse_from_rfc3339("2026-12-01T12:00:00Z").unwrap(),
    )));
    let state = fresh_state(
        store,
        Gates {
            clock: Some(clock.clone()),
            ..Gates::default()
        },
    );
    let mut input = goal_input();
    input.title = "Standing launch plan".into();
    input.due.clear();
    input.period = Some("day".into());
    input.budget = Some(NewGoalBudget {
        amount: 100.0,
        unit: "usd".into(),
        words: None,
    });
    let goal = state
        .run_write(async |write| set_goal(write, owner, SPACE, input).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &goal.key,
    };
    state
        .run_write(async |write| pursue_goal(write, agent, target).await)
        .await
        .unwrap();
    let passing = NewFinding {
        verdict: Some(GoalVerdict::Pass),
        evidence: Some("https://ci.example.com/runs/standing".into()),
        wording_version: Some(goal.terms.checks[0].wording_version),
        ..NewFinding::default()
    };
    state
        .run_write(async |write| add_finding(write, owner, target, "C-1", passing).await)
        .await
        .unwrap();
    let update = NewGoalUpdate {
        headline: Some("Steady progress".into()),
        health: Some(GoalHealthValue::OnTrack),
        ..NewGoalUpdate::default()
    };
    state
        .run_write(async |write| add_goal_update(write, agent, target, update).await)
        .await
        .unwrap();
    record_standing_spend(&state, agent, target, &clock).await;
    goal
}

async fn record_standing_spend(
    state: &LibraryState,
    agent: &Caller,
    target: PursuitTarget<'_>,
    clock: &StepClock,
) {
    let split = SpendInput::builder()
        .amount(Some(20.0))
        .unit(Some("usd".into()))
        .basis(Some("estimated".into()))
        .as_of(Some("2026-12-01T12:00:00Z".into()))
        .period(Some(1))
        .period_amount(Some(20.0))
        .build();
    state
        .run_write(async |write| add_spend_report(write, agent, target, split).await)
        .await
        .unwrap();
    clock.advance(36 * 3600 + 1);
    let mut after = None;
    loop {
        after = state
            .run_write(async |write| change_goal_health(write, after).await)
            .await
            .unwrap();
        if after.is_none() {
            break;
        }
    }
    let unsplit = SpendInput::builder()
        .amount(Some(35.0))
        .unit(Some("usd".into()))
        .basis(Some("estimated".into()))
        .as_of(Some("2026-12-03T00:00:01Z".into()))
        .period(Some(2))
        .unsplit(Some(35.0))
        .build();
    state
        .run_write(async |write| add_spend_report(write, agent, target, unsplit).await)
        .await
        .unwrap();
}

async fn create_dropped_goal(state: &LibraryState, owner: &Caller, agent: &Caller) -> Goal {
    let mut input = goal_input();
    input.title = "Old launch plan".into();
    let old = state
        .run_write(async |write| set_goal(write, owner, SPACE, input).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &old.key,
    };
    let pursued = state
        .run_write(async |write| pursue_goal(write, agent, target).await)
        .await
        .unwrap();
    let drop = GoalDrop {
        reason: "The release was canceled".into(),
        confirm: true,
        revision: Some(pursued.goal.revision),
    };
    state
        .run_write(async |write| drop_goal(write, owner, SPACE, &old.key, drop).await)
        .await
        .unwrap();
    old
}

fn assert_goal_files(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    item: &Value,
    goal: &Goal,
    expected_state: &str,
    work: Option<&CreatedTask>,
) {
    assert_eq!(item["key"], goal.key);
    let data: Value =
        serde_json::from_reader(zip.by_name(item["path"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(data["goal"]["state"], expected_state);
    assert_eq!(data["goal"]["id"], goal.id.to_string());
    assert_eq!(
        data["terms"][0]["checks"][0]["id"],
        goal.terms.checks[0].id.to_string()
    );
    let mut markdown = String::new();
    zip.by_name(item["markdown_path"].as_str().unwrap())
        .unwrap()
        .read_to_string(&mut markdown)
        .unwrap();
    assert!(markdown.contains(&goal.title));
    if goal.standing.is_none() {
        assert!(markdown.contains("The team can use the release\n\nDeadline: 2099-12-31"));
    }
    assert!(markdown.contains("The release is usable"));
    assert!(markdown.contains("Owner: alice"));
    assert_eq!(data["people"][0]["name"], "alice");
    if let Some(task) = work {
        assert_active_goal_details(&data, &markdown, task);
    } else if goal.standing.is_some() {
        assert_standing_goal_details(&data, &markdown);
    } else if expected_state == "active" {
        assert_goal_pursuits(&data, &markdown, PursuitExpect::Released);
        assert_eq!(data["rounds"], json!([]));
        assert_eq!(data["updates"], json!([]));
    } else {
        assert_goal_pursuits(&data, &markdown, PursuitExpect::CodedDrop);
        assert_goal_periods(&data, &markdown, false);
        assert_eq!(data["plans"], json!([]));
        assert!(!markdown.contains("## Plans"));
        assert_eq!(data["rounds"], json!([]));
        assert!(!markdown.contains("## Rounds"));
        assert_eq!(data["spend_reports"], json!([]));
        assert!(!markdown.contains("## Spending reports"));
    }
    assert_eq!(data["verifiers"], json!([]));
}

fn assert_standing_goal_details(data: &Value, markdown: &str) {
    assert_eq!(data["periods"][0]["result"], "held");
    assert!(markdown.contains("Result: Held"));
    let reports = data["spend_reports"].as_array().unwrap();
    assert_eq!(reports.len(), 2);
    assert_eq!(reports[0]["period_number"], 1);
    assert_eq!(reports[0]["period_amount"], 20.0);
    assert_eq!(reports[0]["unsplit_amount"], Value::Null);
    assert_eq!(reports[1]["period_number"], 2);
    assert_eq!(reports[1]["period_amount"], Value::Null);
    assert_eq!(reports[1]["unsplit_amount"], 35.0);
    assert!(markdown.contains("Period 1"));
    assert!(markdown.contains("Period amount: 20 usd"));
    assert!(markdown.contains("Period 2"));
    assert!(markdown.contains("Unsplit amount: 35 usd"));
}

fn assert_active_goal_details(data: &Value, markdown: &str, task: &CreatedTask) {
    assert_goal_pursuits(data, markdown, PursuitExpect::Active);
    assert_goal_periods(data, markdown, true);
    assert_goal_plans(data, markdown);
    assert_goal_rounds(data, markdown);
    assert_goal_spend(data, markdown);
    assert_eq!(
        data["findings"][0]["evidence_note"],
        "The rollout is incomplete"
    );
    assert_eq!(data["updates"][0]["headline"], "The rollout needs review");
    assert_eq!(data["updates"][0]["period_id"], data["periods"][0]["id"]);
    assert_eq!(
        data["updates"][0]["spend_report_id"],
        data["spend_reports"][2]["id"]
    );
    assert_eq!(data["updates"][0]["agent_name"], "research");
    assert_eq!(
        data["updates"][0]["results"][0]["task"],
        task.task_id.expose().as_str()
    );
    assert_eq!(data["updates"][0]["results"][0]["version"], 1);
    assert!(markdown.contains("The rollout is incomplete"));
    assert!(markdown.contains("The rollout needs review"));
    assert!(markdown.contains("Period 1 · Off track · research (for alice)"));
    assert!(markdown.contains("Verified C-1: Retested the rollout"));
    assert!(markdown.contains(&format!("Result: {} v1", task.key)));
}

#[derive(Clone, Copy)]
enum PursuitExpect {
    Active,
    CodedDrop,
    Released,
}

fn assert_goal_pursuits(data: &Value, markdown: &str, expect: PursuitExpect) {
    let pursuits = data["pursuits"].as_array().unwrap();
    assert_eq!(pursuits.len(), 1);
    let pursuit = &pursuits[0];
    assert_eq!(pursuit["agent_name"], "research");
    assert_eq!(pursuit["sponsor_person_id"], data["people"][0]["id"]);
    assert!(pursuit["started_at"].is_string());
    assert!(markdown.contains("## Pursuits"));
    assert!(markdown.contains("research (for alice)"));
    match expect {
        PursuitExpect::Active => {
            assert_eq!(pursuit["ended_at"], Value::Null);
            assert_eq!(pursuit["id"], data["rounds"][0]["pursuit_id"]);
            assert!(markdown.contains("(active)"));
        }
        PursuitExpect::Released => {
            assert!(pursuit["ended_at"].is_string());
            assert_eq!(pursuit["end_reason"], "Handing off to another agent");
            assert_eq!(pursuit["end_reason_code"], Value::Null);
            assert!(pursuit.as_object().unwrap().contains_key("end_reason_code"));
            assert!(markdown.contains(" to "));
            assert!(markdown.contains("Reason: Handing off to another agent"));
        }
        PursuitExpect::CodedDrop => {
            let reason = pursuit["end_reason"].as_str().unwrap();
            assert_eq!(
                reason,
                format!(
                    "not needed: {} was dropped by alice",
                    data["goal"]["key"].as_str().unwrap()
                )
            );
            assert_eq!(pursuit["end_reason_code"], "work_end.goal_dropped");
            assert!(pursuit["end_reason_values"].is_object());
            assert!(markdown.contains(" to "));
            assert!(markdown.contains(&format!("Reason: {reason}")));
        }
    }
}

fn assert_goal_periods(data: &Value, markdown: &str, active: bool) {
    let periods = data["periods"].as_array().unwrap();
    assert!(!periods.is_empty());
    let period = &periods[0];
    assert_eq!(period["number"], 1);
    assert!(period["starts_at"].is_string());
    assert!(period["due_at"].is_string());
    assert!(period["missing_at"].is_string());
    assert!(period["zone"].is_string());
    assert!(markdown.contains("## Reporting periods"));
    assert!(markdown.contains("- Period 1 · "));
    assert!(markdown.contains("Due "));
    assert!(markdown.contains("Missing after "));
    if !active {
        assert_eq!(period["outcome"], "ended");
        assert_eq!(period["finish_state"], "dropped");
        assert_eq!(period["finished_by_person_id"], data["people"][0]["id"]);
        assert_eq!(period["finish_reason"], "The release was canceled");
        assert!(markdown.contains("- Period 1 · Ended"));
        assert!(markdown.contains("The release was canceled"));
    }
}

fn assert_goal_plans(data: &Value, markdown: &str) {
    let plans = data["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 2);
    let rev1 = &plans[0];
    assert_eq!(rev1["number"], 1);
    assert_eq!(rev1["base"], 0);
    assert_eq!(rev1["reason"], "Initial rollout plan");
    assert_eq!(rev1["round_cap"], 4);
    assert_eq!(rev1["agent_name"], "research");
    assert_eq!(rev1["milestones"][0]["number"], 1);
    assert_eq!(rev1["milestones"][0]["name"], "Prepare rollout");
    assert_eq!(rev1["milestones"][0]["checks"][0]["key"], "C-1");
    assert_eq!(rev1["items"].as_array().unwrap().len(), 2);
    assert_eq!(rev1["items"][0]["position"], 0);
    assert_eq!(rev1["items"][0]["milestone_number"], 1);
    assert_eq!(rev1["items"][0]["brief"], "Check the first region.");
    assert_eq!(rev1["items"][0]["checks"][0]["key"], "C-1");
    assert_eq!(rev1["items"][0]["checks"][0]["verifies"], false);
    assert_eq!(rev1["items"][1]["position"], 1);
    assert_eq!(rev1["items"][1]["checks"][0]["verifies"], true);
    let dropped_key = rev1["items"][1]["key"].as_str().unwrap();
    let rev2 = &plans[1];
    assert_eq!(rev2["number"], 2);
    assert_eq!(rev2["base"], 1);
    assert_eq!(rev2["reason"], "Drop redundant check");
    assert_eq!(rev2["items"].as_array().unwrap().len(), 1);
    assert_eq!(rev2["drops"][0]["key"], dropped_key);
    assert_eq!(rev2["drops"][0]["outcome"], "canceled");
    let first = markdown.find("### Plan rev 1 · ").unwrap();
    let second = markdown.find("### Plan rev 2 · ").unwrap();
    let body = &markdown[first..second];
    for line in [
        "research (for alice) · Base rev 0",
        "Round cap: 4",
        "Reason: Initial rollout plan",
        "M1 · Prepare rollout (Serves: C-1)",
        "Check the first region.",
        "Serves: C-1",
        "Verifies: C-1",
    ] {
        assert!(body.contains(line), "plan rev 1 is missing {line:?}");
    }
    assert!(markdown[second..].contains(&format!("{dropped_key} · Canceled")));
}

fn assert_goal_spend(data: &Value, markdown: &str) {
    let reports = data["spend_reports"].as_array().unwrap();
    assert_eq!(reports.len(), 3);
    assert_eq!(reports[0]["amount"], 12.5);
    assert_eq!(reports[0]["unit"], "USD");
    assert_eq!(reports[0]["basis"], "metered");
    assert_eq!(reports[0]["agent_name"], "research");
    assert_eq!(reports[0]["round_id"], data["rounds"][0]["id"]);
    assert_eq!(reports[1]["amount"], 20.0);
    assert_eq!(reports[1]["unit"], "USD");
    assert_eq!(reports[1]["basis"], "estimated");
    assert_eq!(reports[1]["round_id"], Value::Null);
    assert_eq!(reports[2]["amount"], 25.0);
    assert_eq!(reports[2]["unit"], "USD");
    assert_eq!(reports[2]["basis"], "metered");
    assert!(markdown.contains("## Spending reports"));
    assert!(markdown.contains("12.5 USD (Metered)"));
    assert!(markdown.contains("Round 1"));
    assert!(markdown.contains("20 USD (Estimated)"));
    assert!(markdown.contains("25 USD (Metered)"));
}

fn assert_goal_rounds(data: &Value, markdown: &str) {
    let rounds = data["rounds"].as_array().unwrap();
    assert_eq!(rounds.len(), 2);
    let round = &rounds[0];
    assert_eq!(round["number"], 1);
    assert_eq!(round["headline"], "Checked the rollout");
    assert_eq!(round["agent_name"], "research");
    assert_eq!(round["person_id"], data["people"][0]["id"]);
    assert_eq!(round["plan_read_back"], "Review each region");
    assert_eq!(
        data["findings"][1]["evidence_link"],
        "https://ci.example.com/runs/43"
    );
    assert_eq!(data["findings"][1]["round_id"], round["id"]);
    assert_eq!(
        round["found"],
        json!([{
            "words": "The first region is ready",
            "evidence_link": "https://ci.example.com/runs/42",
        }])
    );
    assert_eq!(
        round["decisions"],
        json!([{
            "key": "D-1",
            "choice": "Pause the rollout",
            "reason": "One region is still pending",
            "alternatives_ruled_out": "Release to every region",
            "dead_ends": "Rerunning the same check did not help",
        }])
    );
    assert_eq!(rounds[1]["number"], 2);
    assert_eq!(rounds[1]["headline"], "Checked the pending region");
    let first = markdown.find("### Round 1 · Checked the rollout").unwrap();
    let second = markdown
        .find("### Round 2 · Checked the pending region")
        .unwrap();
    let report = &markdown[first..second];
    for line in [
        "research (for alice)",
        "Plan read-back: Review each region",
        "- The first region is ready",
        "Evidence: https://ci.example.com/runs/42",
        "D-1 · Pause the rollout",
        "Reason: One region is still pending",
        "Alternatives ruled out: Release to every region",
        "Dead ends: Rerunning the same check did not help",
    ] {
        assert!(report.contains(line), "round report is missing {line:?}");
    }
}

async fn record_goal_evidence(
    state: &LibraryState,
    owner: &Caller,
    agent: &Caller,
    goal: &Goal,
) -> CreatedTask {
    let goal_target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &goal.key,
    };
    let finding = NewFinding {
        verdict: Some(GoalVerdict::Fail),
        note: Some("The rollout is incomplete".into()),
        wording_version: Some(goal.terms.checks[0].wording_version),
        ..NewFinding::default()
    };
    state
        .run_write(async |write| add_finding(write, owner, goal_target, "C-1", finding).await)
        .await
        .unwrap();
    state
        .run_write(async |write| pursue_goal(write, agent, goal_target).await)
        .await
        .unwrap();
    record_goal_plans(state, agent, goal_target).await;
    record_goal_rounds(state, agent, goal_target).await;
    let spend = SpendInput::builder()
        .amount(Some(20.0))
        .unit(Some("USD".into()))
        .basis(Some("estimated".into()))
        .as_of(Some(Utc::now().to_rfc3339()))
        .build();
    state
        .run_write(async |write| add_spend_report(write, agent, goal_target, spend).await)
        .await
        .unwrap();
    let task = deliver_goal_task(state, agent, goal).await;
    let update_spend = SpendInput::builder()
        .amount(Some(25.0))
        .unit(Some("USD".into()))
        .basis(Some("metered".into()))
        .as_of(Some(Utc::now().to_rfc3339()))
        .build();
    let update = NewGoalUpdate {
        headline: Some("The rollout needs review".into()),
        health: Some(GoalHealthValue::OffTrack),
        results: vec![NewRoundUsed {
            task: task.task_id.expose().to_owned(),
            version: 1,
        }],
        verified: vec![GoalUpdateVerification {
            check: "C-1".into(),
            text: "Retested the rollout".into(),
        }],
        spend: Some(update_spend),
        ..NewGoalUpdate::default()
    };
    state
        .run_write(async |write| add_goal_update(write, agent, goal_target, update).await)
        .await
        .unwrap();
    task
}

async fn record_goal_plans(state: &LibraryState, agent: &Caller, target: PursuitTarget<'_>) {
    let rev1 = NewPlanRevision {
        addresses: None,
        base: 0,
        reason: "Initial rollout plan".into(),
        round_cap: Some(4),
        milestones: vec![NewPlanMilestone {
            key: None,
            name: "Prepare rollout".into(),
            serves: vec!["C-1".into()],
        }],
        items: vec![
            NewPlanItem::builder()
                .title(Some("Check region".into()))
                .brief(Some("Check the first region.".into()))
                .milestone(Some("#1".into()))
                .serves(vec!["C-1".into()])
                .build(),
            NewPlanItem::builder()
                .title(Some("Verify region".into()))
                .brief(Some("Verify the first region.".into()))
                .verifies(vec!["C-1".into()])
                .blocked_by(vec!["#1".into()])
                .build(),
        ],
    };
    let (goal_id, plan_id) = state
        .run_write(async |write| revise_plan(write, agent, target, rev1).await)
        .await
        .unwrap();
    let recorded = read_plan_revision(state, agent, &goal_id.to_string(), plan_id)
        .await
        .unwrap();
    let kept = recorded.plan.items[0].key.clone();
    let rev2 = NewPlanRevision {
        addresses: None,
        base: 1,
        reason: "Drop redundant check".into(),
        round_cap: Some(4),
        milestones: vec![NewPlanMilestone {
            key: Some("M1".into()),
            name: "Prepare rollout".into(),
            serves: vec!["C-1".into()],
        }],
        items: vec![
            NewPlanItem::builder()
                .task(Some(kept))
                .milestone(Some("M1".into()))
                .serves(vec!["C-1".into()])
                .build(),
        ],
    };
    state
        .run_write(async |write| revise_plan(write, agent, target, rev2).await)
        .await
        .unwrap();
}

async fn record_goal_rounds(state: &LibraryState, agent: &Caller, target: PursuitTarget<'_>) {
    let spend = SpendInput::builder()
        .amount(Some(12.5))
        .unit(Some("USD".into()))
        .basis(Some("metered".into()))
        .as_of(Some((Utc::now() - TimeDelta::minutes(5)).to_rfc3339()))
        .build();
    let round = NewRound::builder()
        .headline("Checked the rollout")
        .plan_read_back(Some("Review each region".into()))
        .spend(Some(spend))
        .found(vec![
            NewRoundFound::builder()
                .words("The first region is ready")
                .evidence_link(Some("https://ci.example.com/runs/42".into()))
                .build(),
        ])
        .decisions(vec![
            DecisionInput::builder()
                .choice("Pause the rollout")
                .reason(Some("One region is still pending".into()))
                .alternatives_ruled_out(Some("Release to every region".into()))
                .dead_ends(Some("Rerunning the same check did not help".into()))
                .build(),
        ])
        .findings(vec![NewRoundFinding {
            check: "C-1".into(),
            finding: NewFinding {
                verdict: Some(GoalVerdict::Fail),
                evidence: Some("https://ci.example.com/runs/43".into()),
                ..NewFinding::default()
            },
        }])
        .build();
    let next = NewRound::builder()
        .headline("Checked the pending region")
        .build();
    for round in [round, next] {
        state
            .run_write(async |write| add_round(write, agent, target, round).await)
            .await
            .unwrap();
    }
}

async fn deliver_goal_task(state: &LibraryState, agent: &Caller, goal: &Goal) -> CreatedTask {
    let input = NewTask::builder()
        .title(TaskTitle::try_from("Prepare the launch".to_owned()).unwrap())
        .goal(Some(goal.key.clone()))
        .build();
    let task = state
        .run_write(async |write| create_task(write, agent, SPACE, input).await)
        .await
        .unwrap();
    let input = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Launch preparation delivered".to_owned()))
                    .build(),
            )
            .unwrap(),
        ))
        .build();
    state
        .run_write(async |write| finish_task(write, agent, target(&task), input).await)
        .await
        .unwrap();
    task
}

#[tokio::test]
async fn space_export_names_who_asked_and_answered_a_question() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let question = AskQuestion::builder()
            .to(owner.person_id.clone())
            .question("Which route should we take?")
            .options(
                vec!["East", "West"]
                    .into_iter()
                    .map(|label| AskQuestionOption::builder().label(label).build())
                    .collect::<Vec<_>>(),
            )
            .build();
        let asked = state
            .run_write(async |write| {
                ask_question(write, &store.fixture.agent, SPACE, question).await
            })
            .await
            .unwrap()
            .request
            .details;
        let Some(RequestWords::Question(words)) = &asked.words else {
            panic!("expected question options");
        };
        let answer = RequestAnswer::builder()
            .option(Some(words.options[1].id.clone()))
            .build();
        let decided = state
            .run_write(async |write| answer_request(write, &owner, SPACE, &asked.id, answer).await)
            .await
            .unwrap();
        let resolution = decided.request.details.resolution.unwrap();
        let markdown =
            export_request_markdown(store, &state, &owner, ExportScope::Space(SPACE), &asked.id)
                .await;
        assert!(markdown.contains("Requested by research at "));
        assert!(markdown.contains("Options:\n\n- East\n- West\n"));
        assert!(markdown.contains("Answer: West\n"));
        assert!(markdown.contains(&format!(
            "Decided by alice at {}.",
            resolution.resolved_at.0.fixed_offset()
        )));
        check_working_task_export(store, &state, &owner).await;
        check_former_member_export(store, &state, &owner).await;
        assert_export_stepped_in(store, &owner).await;
    })
    .await;
}

async fn check_former_member_export(store: &StoreFixture, state: &LibraryState, owner: &Caller) {
    let (bob_id, request_id) = seed_former_member_answer(store, state, owner).await;
    let export = build_export(store, state, owner, ExportScope::Space(SPACE)).await;
    let content = read_export_content(state, &store.streams, owner, &export.id.to_string(), None)
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
    let mut md = String::new();
    zip.by_name(&format!("requests/{request_id}.md"))
        .unwrap()
        .read_to_string(&mut md)
        .unwrap();
    assert!(md.contains("Decided by Bob · former member at "));
    assert!(!md.contains(&bob_id));
    let data: Value =
        serde_json::from_reader(zip.by_name(&format!("requests/{request_id}.json")).unwrap())
            .unwrap();
    let people = data["people"].as_array().unwrap();
    assert!(
        people
            .iter()
            .any(|p| p["id"] == bob_id && p["name"] == "Bob" && p["former"] == true)
    );
    assert!(
        people
            .iter()
            .all(|p| !p["name"].as_str().unwrap().contains('@'))
    );
}

async fn seed_former_member_answer(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
) -> (String, String) {
    let bob_id = Uuid::now_v7().to_string();
    state
        .run_write(async |w| {
            add_person(
                w,
                &owner.tenant_id,
                TenantKind::Org,
                &bob_id,
                PersonDetails::new("bob".into(), "Bob".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, owner, SPACE, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let bob = Caller {
        person_id: bob_id.clone(),
        ..owner.clone()
    };
    let question = AskQuestion::builder()
        .to(bob_id.clone())
        .question("Former member check?")
        .options(vec![AskQuestionOption::builder().label("Yes").build()])
        .build();
    let asked = state
        .run_write(async |w| ask_question(w, &store.fixture.agent, SPACE, question).await)
        .await
        .unwrap()
        .request
        .details;
    let Some(RequestWords::Question(words)) = &asked.words else {
        panic!("expected question options");
    };
    let answer = RequestAnswer::builder()
        .option(Some(words.options[0].id.clone()))
        .build();
    state
        .run_write(async |w| answer_request(w, &bob, SPACE, &asked.id, answer).await)
        .await
        .unwrap();
    state
        .run_write(async |w| remove_person(w, &owner.tenant_id, &bob_id).await)
        .await
        .unwrap();
    (bob_id, asked.id)
}

#[tokio::test]
async fn space_export_names_the_verdict_on_a_review_request() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let created =
            super::finish_and_ask_review_on_delivered(&state, &store.fixture, &owner.person_id)
                .await;
        let task = read_task(&state, &owner, SPACE, &created.key, None)
            .await
            .unwrap()
            .task;
        let Some(RequestRead::Full(review)) = task.review_request else {
            panic!("expected a review request");
        };
        let before_md =
            export_task_markdown(store, &state, &owner, ExportScope::Space(SPACE), &task.key).await;
        assert!(before_md.contains("State: waiting for review\n"));
        assert!(!before_md.contains("State: done\n"));
        assert!(before_md.contains("Agent: "));
        let created_line = before_md
            .lines()
            .find(|line| line.starts_with("Created: "))
            .unwrap();
        assert!(!created_line.contains("(for "));
        let started_line = before_md
            .lines()
            .find(|line| line.starts_with("Started: "))
            .unwrap();
        assert!(!started_line.contains(" by "));
        state
            .run_write(async |write| {
                accept_task(
                    write,
                    &owner,
                    super::space_target(&task.key),
                    AcceptTaskInput::builder().version(1).build(),
                )
                .await
            })
            .await
            .unwrap();

        let markdown =
            export_request_markdown(store, &state, &owner, ExportScope::Space(SPACE), &review.id)
                .await;
        assert!(markdown.contains(&format!("Reviews: {}, result version 1\n", task.key)));
        assert!(markdown.contains("Decision: Accepted\n"));
        let after_md =
            export_task_markdown(store, &state, &owner, ExportScope::Space(SPACE), &task.key).await;
        assert!(after_md.contains("  - Decided at "));
    })
    .await;
}

#[tokio::test]
async fn space_export_keeps_return_reason_on_a_review_request() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let task =
            super::finish_and_ask_review_on_delivered(&state, &store.fixture, &owner.person_id)
                .await;
        let task_read = read_task(&state, &owner, SPACE, &task.key, None)
            .await
            .unwrap()
            .task;
        let Some(RequestRead::Full(review)) = task_read.review_request else {
            panic!("expected a review request");
        };
        let reason = "Include the migration notes.";
        state
            .run_write(async |write| {
                return_task(
                    write,
                    &owner,
                    super::space_target(&task.key),
                    ReturnTaskInput::builder()
                        .version(1)
                        .reason(TaskReason::try_from(reason.to_owned()).unwrap())
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        assert_exported_verdict(store, &state, &owner, &review.id, ("Returned", reason)).await;
    })
    .await;
}

#[tokio::test]
async fn space_export_marks_taken_back_verdict_without_standing_decision() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let (state, agent) = relay_state(&store.fixture, Gates::default());
        let owner = browser(&store.fixture.person);
        let task =
            super::finish_and_ask_review_on_delivered(&state, &store.fixture, &owner.person_id)
                .await;
        let task_read = read_task(&state, &owner, SPACE, &task.key, None)
            .await
            .unwrap()
            .task;
        let Some(RequestRead::Full(review)) = task_read.review_request else {
            panic!("expected a review request");
        };
        let returned = relay_return(
            &state,
            &agent,
            task.task_id.expose(),
            0,
            Some("Return this result for another pass."),
        )
        .await;
        state
            .run_write(async |write| {
                accept_task(
                    write,
                    &owner,
                    super::space_target(&task.key),
                    AcceptTaskInput::builder()
                        .version(1)
                        .review_revision(returned.review_revision)
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        void_decision(&state, &owner, &review.id, &returned.verdict.id).await;
        let state = fresh_state(store, Gates::default());
        let (data, markdown) =
            export_request_files(store, &state, &owner, ExportScope::Space(SPACE), &review.id)
                .await;
        assert_eq!(data["status"], "resolved");
        assert_taken_back_decision(&data["taken_back_decisions"], &owner.person_id, "Returned");
        assert_eq!(
            data["taken_back_decisions"][0]["reason"],
            "Needs another pass."
        );
        assert!(
            markdown.contains("Returned · taken back by alice (Not me) — Needs another pass."),
            "{markdown}"
        );
        assert!(!markdown.contains("Decision: Returned"), "{markdown}");
    })
    .await;
}

async fn assert_exported_verdict(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
    id: &str,
    (decision, reason): (&str, &str),
) {
    let (data, markdown) =
        export_request_files(store, state, owner, ExportScope::Space(SPACE), id).await;
    assert_eq!(data["reason"], reason);
    assert!(
        markdown.contains(&format!("Decision: {decision} — {reason}\n")),
        "{markdown}"
    );
}

async fn export_task_markdown(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
    scope: ExportScope<'_>,
    key: &str,
) -> String {
    let export = build_export(store, state, owner, scope).await;
    let content = read_export_content(state, &store.streams, owner, &export.id.to_string(), None)
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
    let mut markdown = String::new();
    zip.by_name(&format!("tasks/{key}.md"))
        .unwrap()
        .read_to_string(&mut markdown)
        .unwrap();
    markdown
}

#[tokio::test]
async fn space_export_task_markdown_shows_declined_failed_and_unchecked_claim() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let url = "https://example.com/deliverable";
        let (claimed_task, review) =
            seed_declined_claim_task(&state, &store.fixture, &owner, url).await;
        assert_exported_verdict(store, &state, &owner, &review, ("Declined", "not needed")).await;
        let failed_task = seed_failed_task(&state, &store.fixture).await;

        let declined_md = export_task_markdown(
            store,
            &state,
            &owner,
            ExportScope::Space(SPACE),
            &claimed_task.key,
        )
        .await;
        assert!(declined_md.contains("State: declined\n"));
        assert!(!declined_md.contains("State: done\n"));
        assert!(declined_md.contains("- Not checked: Ran lint ("));
        assert!(!declined_md.contains("Verified:"));
        assert!(declined_md.contains(&format!(
            "- Deliverable link: {}/Deliverable doc (https://example.com/deliverable)\n",
            claimed_task.key
        )));
        assert!(declined_md.contains("  - Decided at "));
        assert_decision_markdown(&declined_md);

        let failed_md = export_task_markdown(
            store,
            &state,
            &owner,
            ExportScope::Space(SPACE),
            &failed_task.key,
        )
        .await;
        assert!(failed_md.contains("State: failed\n"));
        let ended_line = failed_md
            .lines()
            .find(|line| line.starts_with("Ended: "))
            .unwrap();
        assert!(!ended_line.contains(" by "));
        assert!(failed_md.contains("Failure: Missing key\n"));
        assert!(failed_md.contains("- Tried: Retried twice\n"));
        assert!(failed_md.contains("- Needed: API key\n"));
        assert!(failed_md.contains("- Next: Add secret\n"));
    })
    .await;
}

fn assert_decision_markdown(md: &str) {
    assert!(md.contains("- Decision: Use SQLite\n"));
    assert!(md.contains("  - Reason: Zero setup\n    for local runs\n"));
    assert!(md.contains("  - Alternatives ruled out: External DB\n"));
    assert!(md.contains("  - Dead ends: In-memory cache\n"));
}

async fn seed_declined_claim_task(
    state: &LibraryState,
    fixture: &Fixture,
    owner: &Caller,
    url: &str,
) -> (CreatedTask, String) {
    let task = fixture.task("Deliverable check").await;
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(url.to_owned()).unwrap())
        .title(Some(
            LinkText::try_from("Deliverable doc".to_owned()).unwrap(),
        ))
        .build();
    state
        .run_write(async |write| link_agent_file(write, &fixture.agent, target(&task), link).await)
        .await
        .unwrap();
    let draft = TaskResultDraft::builder()
        .headline(Some("Checked".to_owned()))
        .decisions(vec![
            DecisionInput::builder()
                .choice("Use SQLite")
                .reason(Some("Zero setup\nfor local runs".to_owned()))
                .alternatives_ruled_out(Some("External DB".to_owned()))
                .dead_ends(Some("In-memory cache".to_owned()))
                .build(),
        ])
        .verified(vec![
            VerifiedItemInput::builder()
                .what("Ran lint")
                .outcome(VerifiedAgentOutcome::Pass)
                .build(),
        ])
        .build();
    let ending = TaskFinishInput::builder()
        .result(Some(TaskResultInput::try_new(draft).unwrap()))
        .review(Some(true))
        .ending(TaskEnding::Done)
        .build();
    state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), ending).await)
        .await
        .unwrap();
    let review = ask_export_review(state, &fixture.agent, owner, &task).await;
    let decline = DeclineTaskInput::builder()
        .version(1)
        .reason(TaskDeclineReason::NotNeeded)
        .build();
    state
        .run_write(async |write| decline_task(write, owner, target(&task), decline).await)
        .await
        .unwrap();
    (task, review)
}

async fn ask_export_review(
    state: &LibraryState,
    agent: &Caller,
    owner: &Caller,
    task: &CreatedTask,
) -> String {
    let review = state
        .run_write(async |write| {
            review_task(
                write,
                agent,
                target(task),
                ReviewTaskInput {
                    reviewer: Some(ReviewerRef::IdOrUsername(owner.person_id.clone())),
                },
            )
            .await
        })
        .await
        .unwrap()
        .request
        .unwrap();
    let RequestRead::Full(review) = review else {
        panic!("expected a review request");
    };
    review.details.id
}

async fn seed_failed_task(state: &LibraryState, fixture: &Fixture) -> CreatedTask {
    let task = fixture.task("Broken build").await;
    let failure = TaskFailureInput::builder()
        .reason(TaskReason::try_from("Missing key".to_owned()).unwrap())
        .tried(Some(
            TaskNote::try_from("Retried twice".to_owned()).unwrap(),
        ))
        .needs(Some(TaskNote::try_from("API key".to_owned()).unwrap()))
        .next(Some(TaskNote::try_from("Add secret".to_owned()).unwrap()))
        .build();
    let ending = TaskFinishInput::builder()
        .ending(TaskEnding::Failed(failure))
        .build();
    state
        .run_write(async |write| finish_task(write, &fixture.agent, target(&task), ending).await)
        .await
        .unwrap();
    // Simulate a server-ended failure (no recorded state-change actor).
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("state_changed_by"), None::<Uuid>)
                .value(Alias::new("state_changed_agent_id"), None::<Uuid>)
                .and_where(
                    Expr::col(Alias::new("random_id"))
                        .eq(decode_task_id(task.task_id.expose()).unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    task
}

async fn check_working_task_export(store: &StoreFixture, state: &LibraryState, owner: &Caller) {
    let task = store.fixture.task("Draft report").await;
    let url = "https://example.com/draft-doc";
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(url.to_owned()).unwrap())
        .title(Some(LinkText::try_from("Draft doc".to_owned()).unwrap()))
        .build();
    state
        .run_write(async |write| {
            link_agent_file(write, &store.fixture.agent, target(&task), link).await
        })
        .await
        .unwrap();
    let asked = ask_and_backdate_check(state, &store.fixture, owner, &task, None).await;

    let md = export_task_markdown(store, state, owner, ExportScope::Space(SPACE), &task.key).await;
    assert!(md.contains("State: waiting\n"));
    assert!(md.contains("## Open questions\n"));
    assert!(md.contains("Include Q4 numbers?"));
    assert!(md.contains("## Files\n"));
    assert!(md.contains("- Link: Draft doc (https://example.com/draft-doc)\n"));

    let asked_id = asked.details.id.clone();
    ask_and_backdate_check(state, &store.fixture, owner, &task, Some(asked)).await;
    let export = build_export(store, state, owner, ExportScope::Space(SPACE)).await;
    let content = read_export_content(state, &store.streams, owner, &export.id.to_string(), None)
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
    let mut after = String::new();
    zip.by_name(&format!("tasks/{}.md", task.key))
        .unwrap()
        .read_to_string(&mut after)
        .unwrap();
    assert!(!after.contains("## Open questions\n"));
    assert!(after.contains("State: working\n"));
    let mut req_md = String::new();
    zip.by_name(&format!("requests/{asked_id}.md"))
        .unwrap()
        .read_to_string(&mut req_md)
        .unwrap();
    assert!(req_md.contains("Status: resolved\n"));
    let mut req_json = String::new();
    zip.by_name(&format!("requests/{asked_id}.json"))
        .unwrap()
        .read_to_string(&mut req_json)
        .unwrap();
    let req_data: Value = serde_json::from_str(&req_json).unwrap();
    assert_eq!(req_data["status"], "resolved");
}

#[tokio::test]
async fn space_export_lapsed_planned_task_separates_planner_and_previous_agent() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let planned = seed_lapsed_planned_task(&state, &store.fixture, &owner).await;

        let md = export_task_markdown(
            store,
            &state,
            &owner,
            ExportScope::Space(SPACE),
            &planned.key,
        )
        .await;
        assert!(md.contains("State: planned\n"), "{md}");
        assert!(md.contains("Agent: research (for alice)\n"), "{md}");
        assert!(
            md.contains("Previous agent: Other sponsor (for bob)\n"),
            "{md}"
        );
        assert!(!md.contains("Agent: Other sponsor (for alice)"), "{md}");
    })
    .await;
}

async fn seed_lapsed_planned_task(
    state: &LibraryState,
    fixture: &Fixture,
    owner: &Caller,
) -> CreatedTask {
    let parent = fixture.task("Parent").await;
    let planner = fixture.agent.clone();
    let planned = state
        .run_write(async |w| {
            plan_task(
                w,
                &planner,
                SPACE,
                parent.task_id.expose(),
                TaskTitle::try_from("Handed back".to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let bob_id = Uuid::now_v7().to_string();
    state
        .run_write(async |w| {
            add_person(
                w,
                &owner.tenant_id,
                TenantKind::Org,
                &bob_id,
                PersonDetails::new("bob".into(), "bob".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, owner, SPACE, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let other = fixture
        .agent_named(
            &Caller {
                person_id: bob_id,
                ..owner.clone()
            },
            "Other sponsor",
        )
        .await;
    state
        .run_write(async |w| claim_task(w, &other, target(&planned)).await)
        .await
        .unwrap();
    expire_task_claim(state, fixture, &planned).await;
    planned
}

async fn expire_task_claim(state: &LibraryState, fixture: &Fixture, task: &CreatedTask) {
    let lapsed = (Utc::now() - TimeDelta::hours(48)).fixed_offset();
    let started = (Utc::now() - TimeDelta::hours(49)).fixed_offset();
    let id = decode_task_id(task.task_id.expose()).unwrap();
    fixture
        .database
        .execute(
            &Query::update()
                .table(Alias::new("space_task"))
                .value(Alias::new("claim_lapses_at"), lapsed)
                .value(Alias::new("claim_lease_started_at"), started)
                .value(Alias::new("last_holder_write_at"), started)
                .and_where(Expr::col(Alias::new("random_id")).eq(id))
                .to_owned(),
        )
        .await
        .unwrap();
    let mut after = None;
    while let Some(next) = state
        .run_write(async |w| change_lapsed_claims(w, after).await)
        .await
        .unwrap()
    {
        after = Some(next);
    }
}

async fn ask_and_backdate_check(
    state: &LibraryState,
    fixture: &Fixture,
    owner: &Caller,
    task: &CreatedTask,
    existing: Option<PersonRequest>,
) -> PersonRequest {
    let Some(asked) = existing else {
        let question = AskQuestion::builder()
            .to(owner.person_id.clone())
            .question("Include Q4 numbers?")
            .options(vec![
                AskQuestionOption::builder().label("Yes").build(),
                AskQuestionOption::builder().label("No").build(),
            ])
            .task_id(Some(task.task_id.clone()))
            .wait(true)
            .build();
        return state
            .run_write(async |write| ask_question(write, &fixture.agent, SPACE, question).await)
            .await
            .unwrap()
            .request;
    };
    let Some(RequestWords::Question(words)) = &asked.details.words else {
        panic!("expected question options");
    };
    let answer = RequestAnswer::builder()
        .option(Some(words.options[0].id.clone()))
        .hold(Some(true))
        .build();
    state
        .run_write(async |write| {
            answer_request(write, owner, SPACE, &asked.details.id, answer).await
        })
        .await
        .unwrap();
    backdate(fixture, &asked.details.id).await.unwrap();
    asked
}

pub(super) async fn export_request_markdown(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
    scope: ExportScope<'_>,
    id: &str,
) -> String {
    export_request_files(store, state, owner, scope, id).await.1
}

async fn export_request_files(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
    scope: ExportScope<'_>,
    id: &str,
) -> (Value, String) {
    let export = build_export(store, state, owner, scope).await;
    let content = read_export_content(state, &store.streams, owner, &export.id.to_string(), None)
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
    let mut markdown = String::new();
    zip.by_name(&format!("requests/{id}.md"))
        .unwrap()
        .read_to_string(&mut markdown)
        .unwrap();
    let data =
        serde_json::from_reader(zip.by_name(&format!("requests/{id}.json")).unwrap()).unwrap();
    (data, markdown)
}

#[tokio::test]
async fn space_export_names_the_agent_that_withdrew_the_request() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let agent = &store.fixture.agent;
        let request = propose_knowledge_batch(&state, agent).await;
        let id = &request.details.id;
        state
            .run_write(async |write| {
                withdraw_person_request(write, agent, PersonRequestTarget::Id(id), None).await
            })
            .await
            .unwrap();

        let markdown =
            export_request_markdown(store, &state, &owner, ExportScope::Space(SPACE), id).await;
        assert_eq!(
            markdown.matches("Withdrawn by research at ").count(),
            3,
            "{markdown}"
        );
        assert!(!markdown.contains("Decided by"), "{markdown}");
    })
    .await;
}

#[tokio::test]
async fn space_export_records_who_ended_a_viewers_request_and_why() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let (member, _) = org_member(
            &state,
            &TestCallerResolver::default(),
            &owner,
            "member",
            &[SPACE],
        )
        .await;
        let agent = store.fixture.agent_named(&member, "Researcher").await;
        let request = propose_knowledge_batch(&state, &agent).await;
        change_space_member_role(&state, &owner, SPACE, "member", SpaceRole::Viewer)
            .await
            .unwrap();

        let markdown = export_request_markdown(
            store,
            &state,
            &owner,
            ExportScope::Space(SPACE),
            &request.details.id,
        )
        .await;
        assert_eq!(
            markdown.matches("Withdrawn by alice at ").count(),
            3,
            "{markdown}"
        );
        assert!(
            markdown.contains("Reason: member became a Viewer of Team"),
            "{markdown}"
        );
        assert!(!markdown.contains("Decided by"), "{markdown}");
    })
    .await;
}

#[tokio::test]
async fn space_export_omits_erased_proposal_name_from_erase_approval() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(
            store,
            Gates {
                decision_pages: lorebay_core::DecisionPages {
                    step_up: true,
                    ..Default::default()
                },
                personal_context_erasure: Some(store.fixture.personal_context_erasure.clone()),
                ..Gates::default()
            },
        );
        let owner = browser(&store.fixture.person);
        let (id, pending) = approved_proposal_erase_id(&state, &store.fixture.agent, &owner).await;
        let markdown =
            export_request_markdown(store, &state, &owner, ExportScope::Space(SPACE), &id).await;
        assert!(
            markdown.contains("Erase the Knowledge entry for good"),
            "{markdown}"
        );
        assert!(!markdown.contains("Milk"), "{markdown}");
        let (data, markdown) =
            export_request_files(store, &state, &owner, ExportScope::Space(SPACE), &pending).await;
        for text in [data.to_string(), markdown] {
            assert!(!text.contains("Proposed"), "{text}");
            assert!(!text.contains("Milk"), "{text}");
        }
    })
    .await;
}

async fn approved_proposal_erase_id(
    state: &LibraryState,
    agent: &Caller,
    owner: &Caller,
) -> (String, String) {
    let pending = state
        .run_write(async |write| {
            lorebay_core::submit_person_request(
                write,
                owner,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Dairy/Milk".to_owned(),
                        None,
                        "Summary".to_owned(),
                        "Proposed".to_owned(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    super::person_requests::relays::decline(state, owner, SPACE, &pending.details.id).await;
    let child = &pending.details.proposals[0];
    let input: lorebay_core::AskControlOperation = serde_json::from_value(serde_json::json!({
        "operation": "erase_knowledge",
        "arguments": {"proposal": child.id, "name": "Milk"}
    }))
    .unwrap();
    let asked = state
        .run_write(async |write| {
            lorebay_core::ask_control_operation(write, agent, Some(SPACE), input).await
        })
        .await
        .unwrap();
    let id = asked.request.details.id;
    super::person_requests::control_changes::approve(state, owner, &id)
        .await
        .unwrap();
    (id, pending.details.id)
}

#[tokio::test]
async fn space_export_omits_voider_of_erased_proposal() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let (state, agent) = relay_state(
            &store.fixture,
            Gates {
                decision_pages: lorebay_core::DecisionPages {
                    step_up: true,
                    ..Default::default()
                },
                ..Gates::default()
            },
        );
        let owner = browser(&store.fixture.person);
        let bob = person(&store.fixture, "bob").await.unwrap();
        member(&store.fixture, "bob", SpaceRole::Owner)
            .await
            .unwrap();
        let relayer = Caller {
            agent_sign_in_id: agent.agent_sign_in_id.clone(),
            channel: agent.channel,
            ..store.fixture.agent_named(&bob, "Bob relay").await
        };
        let pending = propose_knowledge_batch(&state, &agent).await;
        let id = &pending.details.id;
        decline(&state, &relayer, SPACE, id).await;
        let declined = decision(&store.fixture, id).await;
        void(&state, &bob, id, declined).await;
        state
            .run_write(async |write| {
                withdraw_person_request(write, &agent, PersonRequestTarget::Id(id), None).await
            })
            .await
            .unwrap();
        let child = &pending.details.proposals[0];
        erase_text(&state, &owner, (&child.id, &child.proposed_title))
            .await
            .unwrap();
        let state = fresh_state(store, Gates::default());
        let export = build_export(store, &state, &owner, ExportScope::Space(SPACE)).await;
        let content =
            read_export_content(&state, &store.streams, &owner, &export.id.to_string(), None)
                .await
                .unwrap();
        let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
        let data = zip_json(&mut zip, &format!("requests/{id}.json"));
        let manifest = zip_json(&mut zip, "manifest.json");
        assert_eq!(data["proposals"].as_array().unwrap().len(), 1);
        assert_eq!(data["proposals"][0]["id"], pending.details.proposals[1].id);
        for people in [&data["people"], &manifest["people"]] {
            assert!(
                people
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|p| p["id"] != bob.person_id),
                "{people}"
            );
        }
    })
    .await;
}

#[tokio::test]
async fn space_export_keeps_a_taken_back_knowledge_approval() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let (state, agent) = relay_state(&store.fixture, Gates::default());
        let owner = browser(&store.fixture.person);
        let proposer = store.fixture.agent_named(&owner, "Harbor").await;
        let pending = propose_knowledge_batch(&state, &proposer).await;
        let approved = relay_approval(&state, &agent, &pending, 0).await;
        take_back_approval(&state, &owner, &approved.details.proposals[0].target.id, 1).await;
        let id = &pending.details.id;
        state
            .run_write(async |write| {
                withdraw_person_request(write, &proposer, PersonRequestTarget::Id(id), None).await
            })
            .await
            .unwrap();
        let state = fresh_state(store, Gates::default());
        let (data, markdown) =
            export_request_files(store, &state, &owner, ExportScope::Space(SPACE), id).await;
        let proposal = data["proposals"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == pending.details.proposals[0].id)
            .unwrap();
        assert_eq!(proposal["new_content"], "Body");
        assert_eq!(proposal["status"], "withdrawn");
        assert_eq!(proposal["decision"], Value::Null);
        assert_taken_back_decision(
            &proposal["taken_back_decisions"],
            &owner.person_id,
            "Approved",
        );
        assert!(
            markdown.contains("Approved · taken back by alice (Not me)"),
            "{markdown}"
        );
        assert!(markdown.contains("Withdrawn by Harbor at "), "{markdown}");
        assert!(!markdown.contains("Decision: Approved"), "{markdown}");
    })
    .await;
}

#[tokio::test]
async fn space_export_keeps_a_taken_back_approval_request() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let (state, agent) = relay_state(&store.fixture, Gates::default());
        let owner = browser(&store.fixture.person);
        let task = store.fixture.task("Prepare the release").await;
        let input = AskApproval::builder()
            .to(owner.person_id.clone())
            .action("Publish the guide")
            .task_id(Some(task.task_id.clone()))
            .build();
        let asked = state
            .run_write(async |write| ask_approval(write, &agent, SPACE, input).await)
            .await
            .unwrap()
            .request;
        let id = &asked.details.id;
        let input = RequestDecline::builder()
            .quote(Some("Do not publish the guide.".to_owned()))
            .build();
        state
            .run_write(async |write| decline_request(write, &agent, SPACE, id, input).await)
            .await
            .unwrap();
        let decision = decision(&store.fixture, id).await;
        void(&state, &owner, id, decision).await;
        state
            .run_write(async |write| {
                withdraw_person_request(write, &agent, PersonRequestTarget::Id(id), None).await
            })
            .await
            .unwrap();
        let state = fresh_state(store, Gates::default());
        let (data, markdown) =
            export_request_files(store, &state, &owner, ExportScope::Space(SPACE), id).await;
        assert_taken_back_decision(&data["taken_back_decisions"], &owner.person_id, "Declined");
        assert!(
            markdown.contains("Declined · taken back by alice (Not me)"),
            "{markdown}"
        );
        assert!(markdown.contains("Withdrawn by research at "), "{markdown}");
    })
    .await;
}

fn assert_taken_back_decision(decisions: &Value, owner: &str, outcome: &str) {
    let decisions = decisions.as_array().unwrap();
    assert_eq!(decisions.len(), 1);
    assert_eq!(decisions[0]["outcome"], outcome);
    assert_eq!(decisions[0]["voided_by"]["id"], owner);
    assert_eq!(decisions[0]["voided_by"]["name"], "alice");
    assert!(Uuid::parse_str(decisions[0]["id"].as_str().unwrap()).is_ok());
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
        assert_knowledge_provenance(&mut zip, &approved.target.id, &owner.person_id);
        check_direct_knowledge_export(store, &state, &owner).await;
    })
    .await;
}

async fn check_direct_knowledge_export(store: &StoreFixture, state: &LibraryState, owner: &Caller) {
    let entry = NewKnowledgeEntry::new(
        "Direct note".to_owned(),
        None,
        "Direct summary".to_owned(),
        "Body".to_owned(),
    )
    .unwrap();
    let KnowledgeWriteOutcome::Direct(written) = state
        .run_write(async |write| create_knowledge_entry(write, owner, SPACE, entry).await)
        .await
        .unwrap()
    else {
        panic!("expected direct knowledge creation");
    };
    let direct_id = written.entry.id;
    let direct_export = build_export(store, state, owner, ExportScope::Space(SPACE)).await;
    let direct_content = read_export_content(
        state,
        &store.streams,
        owner,
        &direct_export.id.to_string(),
        None,
    )
    .await
    .unwrap();
    let mut direct_zip = ZipArchive::new(Cursor::new(bytes(direct_content).await)).unwrap();
    assert_direct_knowledge_provenance(&mut direct_zip, &direct_id, &owner.person_id);
}

fn assert_knowledge_provenance(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    entry_id: &str,
    owner_id: &str,
) {
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    let item = manifest["spaces"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == entry_id)
        .unwrap();
    assert_eq!(item["version"], 1);
    assert_eq!(item["author"]["id"], owner_id);
    assert_eq!(item["author"]["agent"], "research");
    assert_eq!(item["approver"]["id"], owner_id);
    assert!(DateTime::parse_from_rfc3339(item["version_at"].as_str().unwrap()).is_ok());
    let mut md = String::new();
    zip.by_name(item["path"].as_str().unwrap())
        .unwrap()
        .read_to_string(&mut md)
        .unwrap();
    assert!(md.starts_with("Version: v1\nAuthor: research (for alice)\nApprover: alice\nDate: "));
    assert!(md.contains("\n---\n\n"));
    let people = manifest["people"].as_array().unwrap();
    assert!(
        people
            .iter()
            .any(|p| p["id"] == owner_id && p["name"] == "alice")
    );
}

fn assert_direct_knowledge_provenance(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    entry_id: &str,
    owner_id: &str,
) {
    let manifest: Value = serde_json::from_reader(zip.by_name("manifest.json").unwrap()).unwrap();
    let item = manifest["spaces"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == entry_id)
        .unwrap();
    assert_eq!(item["version"], 1);
    assert_eq!(item["author"]["id"], owner_id);
    assert!(item["author"].get("agent").is_none());
    assert!(item.get("approver").is_none());
    assert!(DateTime::parse_from_rfc3339(item["version_at"].as_str().unwrap()).is_ok());
    let mut md = String::new();
    zip.by_name(item["path"].as_str().unwrap())
        .unwrap()
        .read_to_string(&mut md)
        .unwrap();
    assert!(md.starts_with("Version: v1\nAuthor: alice\nDate: "));
    assert!(!md.contains("Approver:"));
    assert!(md.contains("\n---\n\nBody"));
}

#[tokio::test]
async fn export_omits_address_of_erased_untitled_link() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let task = store.fixture.task("Cited notes").await;
        let address = "https://example.com/private-notes";
        finish_with_link_as_evidence(&state, store, &task, address).await;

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
    store: &StoreFixture,
    task: &CreatedTask,
    address: &str,
) {
    let fixture = &store.fixture;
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
        .evidence(Some(file.id.clone()))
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
    erase_scope(
        store,
        (ScopeKind::File, uid(&file.id)),
        uid(&fixture.person.tenant_id),
        Some(task.space_id),
    )
    .await;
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
    assert!(markdown.contains("# Knowledge proposals\n"));
    assert!(markdown.contains("Requested by research at "));
    assert!(markdown.contains("Rationale: Improve the guide\n"));
    assert_eq!(
        markdown
            .matches("Proposed text:\n\n```\nBody\n```\n")
            .count(),
        2
    );
    let duplicate = format!("Duplicate of Release: {note}");
    for (proposal, (code, outcome, reason)) in proposals.into_iter().zip([
        ("decline_knowledge", "Declined", Some(duplicate.as_str())),
        ("approve_knowledge", "Approved", None),
    ]) {
        let decision = decisions
            .iter()
            .find(|item| item["id"] == proposal.id)
            .unwrap();
        assert_eq!(decision["new_content"], "Body");
        assert_eq!(decision["new_summary"], "Summary");
        assert_eq!(decision["rationale"], "Improve the guide");
        assert_eq!(decision["decision"], code);
        assert_eq!(decision["reason"].as_str(), reason);
        assert_eq!(decision["entry_id"], proposal.target.id);
        let key = proposal.target.key.as_deref().unwrap();
        assert_eq!(decision["entry_key"], key);
        assert_eq!(decision["decided_by"], owner);
        assert!(DateTime::parse_from_rfc3339(decision["decided_at"].as_str().unwrap()).is_ok());
        let heading = format!("## {key} ");
        let section = markdown.split_once(&heading).unwrap().1;
        let line = section
            .lines()
            .find(|line| line.starts_with("Decision:"))
            .unwrap();
        assert!(line.starts_with(&format!("Decision: {outcome} by alice at ")));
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
        erase_and_check_space(
            store,
            &state,
            (&admin, tenant_id, space_id),
            (space_export.id, ns_export.id, ns_zip),
        )
        .await;
        let ns = get_export(&state, &admin, ExportRead::Id(&ns_export.id.to_string()))
            .await
            .unwrap();
        assert!(matches!(ns.state, ExportState::Voided));

        erase_scope(store, (ScopeKind::Tenant, tenant_id), tenant_id, None).await;
        wait_until(|| async { listing(store, "").await.is_empty() }).await;
        for id in [ns_export.id, space_export.id] {
            let gone = get_export(&state, &admin, ExportRead::Id(&id.to_string())).await;
            assert!(matches!(gone, Err(ExportError::NotFound)));
        }
        purge.stop().await;
    })
    .await;
}

async fn erase_and_check_space(
    store: &StoreFixture,
    state: &LibraryState,
    (admin, tenant_id, space_id): (&Caller, Uuid, Uuid),
    (space_export_id, ns_export_id, ns_zip): (Uuid, Uuid, String),
) {
    let member = add_test_member(state, admin).await;
    let stranger = other_tenant(&store.fixture).await;
    erase_scope(
        store,
        (ScopeKind::Space, space_id),
        tenant_id,
        Some(space_id),
    )
    .await;
    assert_deleted_space_export(
        store,
        state,
        (admin, &member, &stranger),
        (space_export_id, ns_export_id),
    )
    .await;
    wait_until(|| async { listing(store, "").await == vec![ns_zip.clone()] }).await;
    assert_deleted_space_export(
        store,
        state,
        (admin, &member, &stranger),
        (space_export_id, ns_export_id),
    )
    .await;
}

async fn add_test_member(state: &LibraryState, admin: &Caller) -> Caller {
    let id = Uuid::now_v7().to_string();
    state
        .run_write(async |w| {
            add_person(
                w,
                &admin.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new("carol".into(), "Carol".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, admin, SPACE, "carol", SpaceRole::Viewer)
        .await
        .unwrap();
    Caller {
        person_id: id,
        org_role: Some(OrgRole::Member),
        ..admin.clone()
    }
}

async fn assert_deleted_space_export(
    store: &StoreFixture,
    state: &LibraryState,
    (admin, member, stranger): (&Caller, &Caller, &Caller),
    (space_id, ns_id): (Uuid, Uuid),
) {
    let id_text = space_id.to_string();
    let seen = get_export(state, admin, ExportRead::Id(&id_text))
        .await
        .unwrap();
    assert!(matches!(seen.state, ExportState::Voided));
    assert!(matches!(seen.scope, ExportScopeKind::Space));
    assert!(seen.space.is_none());
    assert!(seen.name.is_empty());
    let err = read_export_content(state, &store.streams, admin, &id_text, None)
        .await
        .unwrap_err();
    assert!(matches!(err, ExportError::VoidedSpaceDeleted));
    let problem = err.problem().unwrap();
    assert_eq!(problem.code.status, 409);
    assert_eq!(problem.code.code, "export.voided");
    assert_eq!(
        problem
            .members
            .as_map()
            .get("cause")
            .and_then(Value::as_str),
        Some("space_deleted")
    );
    for other in [member, stranger] {
        assert!(matches!(
            get_export(state, other, ExportRead::Id(&id_text)).await,
            Err(ExportError::NotFound)
        ));
        assert!(matches!(
            read_export_content(state, &store.streams, other, &id_text, None).await,
            Err(ExportError::NotFound)
        ));
    }
    {
        let tx = store.fixture.database.begin().await.unwrap();
        let asked = (&AllowAll as &dyn CallerPolicy, &Catalogs::new(&[]));
        assert!(
            savable_exports_in(&tx, asked, admin, &[space_id])
                .await
                .unwrap()
                .is_empty()
        );
    }
    let newest = get_export(state, admin, ExportRead::Scope(ExportScope::Namespace))
        .await
        .unwrap();
    assert_eq!(newest.id, ns_id);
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
async fn savable_exports_leaves_out_export_for_a_personal_token() {
    with_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let person = &store.fixture.person;
        let export = build_export(store, &state, person, ExportScope::Space(SPACE)).await;
        assert!(savable(store, person, export.id).await);
        let mut token_caller = person.clone();
        token_caller.token = Some(
            TokenIdentity::builder()
                .id(Uuid::now_v7().to_string())
                .name("release-bot")
                .space(None)
                .can(TokenGrant::ReadWrite)
                .build(),
        );
        assert!(!savable(store, &token_caller, export.id).await);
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
            covers_record: None,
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
            "record_erasure_since",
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

#[tokio::test]
async fn savable_exports_leaves_out_export_when_host_refuses_its_download() {
    with_local_blob_stores(async |store| {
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
async fn deleting_file_version_revokes_ready_export() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Exported report").await;
        let file = uploaded_as(store, (&f.agent, SPACE), &task, "report.txt", b"Report").await;
        let state = fresh_state(
            store,
            Gates {
                personal_context_erasure: Some(f.personal_context_erasure.clone()),
                ..Gates::default()
            },
        );
        let export = build_export(store, &state, &f.person, ExportScope::Space(SPACE)).await;
        delete(&state, &f.person, target(&task), &file.key)
            .await
            .unwrap();
        let refused = read_export_content(
            &state,
            &store.streams,
            &f.person,
            &export.id.to_string(),
            None,
        )
        .await;
        assert!(matches!(refused, Err(ExportError::Voided { .. })));
    })
    .await;
}

async fn add_named_member(
    state: &LibraryState,
    owner: &Caller,
    name: &str,
    username: &str,
) -> Caller {
    let id = Uuid::now_v7().to_string();
    let details = PersonDetails::new(username.to_owned(), name.to_owned()).unwrap();
    state
        .run_write(async |w| add_person(w, &owner.tenant_id, TenantKind::Org, &id, details).await)
        .await
        .unwrap();
    add_space_member(state, owner, SPACE, username, SpaceRole::Contributor)
        .await
        .unwrap();
    let mut caller = owner.clone();
    caller.person_id = id;
    caller.org_role = Some(OrgRole::Member);
    caller
}

fn zip_json(zip: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> Value {
    serde_json::from_reader(zip.by_name(name).unwrap()).unwrap()
}

fn zip_text(zip: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> String {
    let mut text = String::new();
    zip.by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn find_export_person<'a>(people: &'a Value, id: &str) -> &'a Value {
    people
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["id"].as_str() == Some(id))
        .unwrap_or_else(|| panic!("missing person {id} in {people}"))
}

struct FormerExportRefs<'a> {
    ana_old: &'a str,
    sam_left: &'a str,
    ana_new: &'a str,
    old_task_key: &'a str,
    new_task_key: &'a str,
    request_id: &'a str,
    comments: &'a [String],
}

async fn add_entry_comment(
    state: &LibraryState,
    who: &Caller,
    entry_key: &str,
    body: &str,
) -> String {
    use lorebay_core::{
        CommentCall, CommentRecordRef, CommentTarget, NewComment, WriteOperation, add_comment,
        prepare_comment_call,
    };
    let target_comment = CommentTarget {
        space: SPACE,
        record: CommentRecordRef::Entry(entry_key),
    };
    let ids = prepare_comment_call(
        state,
        who,
        CommentCall {
            target: target_comment,
            operation: WriteOperation::AddComment,
            number: None,
        },
    )
    .await
    .unwrap();
    state
        .run_write(async |w| {
            add_comment(
                w,
                who,
                target_comment,
                NewComment::builder().body(body).build(),
                &ids,
            )
            .await
        })
        .await
        .unwrap()
        .comment
        .id
        .to_string()
}

fn assert_manifest_and_tasks_former(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    manifest: &Value,
    refs: &FormerExportRefs<'_>,
) {
    let old_m = find_export_person(&manifest["people"], refs.ana_old);
    let sam_m = find_export_person(&manifest["people"], refs.sam_left);
    let new_m = find_export_person(&manifest["people"], refs.ana_new);
    assert_eq!(old_m["name"], "Ana Ruiz");
    assert_eq!(old_m["former"], true);
    assert_eq!(sam_m["former"], true);
    assert_eq!(new_m["name"], "Ana Ruiz");
    assert!(new_m.get("former").is_none());

    let space = &manifest["spaces"][0];
    let task_item = |key: &str| {
        space["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["key"].as_str() == Some(key))
            .unwrap()
    };
    let old_item = task_item(refs.old_task_key);
    let task_old_json = zip_json(zip, old_item["path"].as_str().unwrap());
    assert_eq!(task_old_json["task"]["person_former"], true);
    assert_eq!(task_old_json["task"]["state_changed_by_id"], refs.ana_old);
    assert_eq!(task_old_json["task"]["state_changed_by_former"], true);
    assert!(
        task_old_json["task"]["review_words"]
            .as_str()
            .is_some_and(|w| w.contains("Ana Ruiz · former member")),
        "{}",
        task_old_json["task"]["review_words"]
    );
    assert!(
        task_old_json["results"][0]["review_words"]
            .as_str()
            .is_some_and(|w| w.contains("Ana Ruiz · former member")),
        "{}",
        task_old_json["results"][0]["review_words"]
    );
    assert_eq!(
        find_export_person(&task_old_json["people"], refs.ana_old)["former"],
        true
    );
    let task_old_md = zip_text(zip, old_item["markdown_path"].as_str().unwrap());
    assert!(
        task_old_md.contains("Ana Ruiz · former member"),
        "{task_old_md}"
    );

    let new_item = task_item(refs.new_task_key);
    let task_new_json = zip_json(zip, new_item["path"].as_str().unwrap());
    assert!(task_new_json["task"].get("person_former").is_none());
    assert!(
        find_export_person(&task_new_json["people"], refs.ana_new)
            .get("former")
            .is_none()
    );
    let task_new_md = zip_text(zip, new_item["markdown_path"].as_str().unwrap());
    assert!(!task_new_md.contains("former member"), "{task_new_md}");
}

fn assert_request_and_comments_former(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    manifest: &Value,
    refs: &FormerExportRefs<'_>,
) {
    let space = &manifest["spaces"][0];
    let req_item = space["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(refs.request_id))
        .unwrap();
    let req_json = zip_json(zip, req_item["path"].as_str().unwrap());
    assert_eq!(
        find_export_person(&req_json["people"], refs.ana_old)["former"],
        true
    );
    let req_md = zip_text(zip, req_item["markdown_path"].as_str().unwrap());
    assert!(
        req_md.contains("Requested by Ana Ruiz · former member at "),
        "{req_md}"
    );

    let comment_path = space["comments"][0]["path"].as_str().unwrap();
    let comments_json = zip_json(zip, comment_path);
    let comments = comments_json["comments"].as_array().unwrap();
    let old_c = comments
        .iter()
        .find(|c| c["id"].as_str() == Some(&refs.comments[0]))
        .unwrap();
    let sam_c = comments
        .iter()
        .find(|c| c["id"].as_str() == Some(&refs.comments[1]))
        .unwrap();
    assert_eq!(old_c["author"]["name"], "Ana Ruiz");
    assert_eq!(old_c["author"]["former"], true);
    assert_eq!(sam_c["author"]["former"], true);
}

async fn seed_draft_request(state: &LibraryState, caller: &Caller) -> String {
    let proposal = PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(
            "Ana draft".into(),
            None,
            "Draft summary".into(),
            "Body".into(),
        )
        .unwrap(),
        rationale: None,
    };
    state
        .run_write(async |w| {
            let src = PersonRequestSource::Space(SPACE);
            submit_person_requests(w, caller, src, vec![proposal]).await
        })
        .await
        .unwrap()
        .remove(0)
        .person_request
        .details
        .id
}

async fn create_release_entry(state: &LibraryState, owner: &Caller) -> String {
    let entry = NewKnowledgeEntry::new(
        "Release".to_owned(),
        None,
        "Release notes".to_owned(),
        "Body".to_owned(),
    )
    .unwrap();
    let KnowledgeWriteOutcome::Direct(entry) = state
        .run_write(async |w| create_knowledge_entry(w, owner, SPACE, entry).await)
        .await
        .unwrap()
    else {
        panic!("expected direct knowledge entry");
    };
    entry.entry.key
}

async fn finish_old_task(state: &LibraryState, agent: &Caller, task: &CreatedTask) {
    let draft = TaskResultDraft::builder()
        .headline(Some("Old Ana result".to_owned()))
        .build();
    let ending = TaskFinishInput::builder()
        .result(Some(TaskResultInput::try_new(draft).unwrap()))
        .ending(TaskEnding::Done)
        .build();
    state
        .run_write(async |w| finish_task(w, agent, target(task), ending).await)
        .await
        .unwrap();
}

async fn seed_former_restorer_and_mention(
    state: &LibraryState,
    owner: &Caller,
    entry_key: &str,
) -> (String, String) {
    let mia_id = Uuid::now_v7().to_string();
    let mia_details = PersonDetails::new("mia".to_owned(), "Mia Restorer".to_owned()).unwrap();
    state
        .run_write(async |w| {
            add_person(w, &owner.tenant_id, TenantKind::Org, &mia_id, mia_details).await
        })
        .await
        .unwrap();
    add_space_member(state, owner, SPACE, "mia", SpaceRole::Owner)
        .await
        .unwrap();
    let mut mia = owner.clone();
    mia.person_id = mia_id.clone();
    mia.org_role = Some(OrgRole::Member);
    let nina = add_named_member(state, owner, "Nina Mention", "nina").await;
    let v1 = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry_key.into())).unwrap(),
        1,
    )
    .unwrap();
    let change = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        Some("Updated".into()),
        None,
        None,
    )
    .unwrap();
    state
        .run_write(async |w| change_knowledge_entry(w, owner, SPACE, v1, change).await)
        .await
        .unwrap();
    let v2 = VersionedKnowledgeTarget::new(
        KnowledgeTarget::new(None, Some(entry_key.into())).unwrap(),
        2,
    )
    .unwrap();
    state
        .run_write(async |w| roll_back_knowledge_entry(w, &mia, SPACE, v2, 1).await)
        .await
        .unwrap();
    add_entry_comment(state, owner, entry_key, "@nina please check").await;
    state
        .run_write(async |w| leave_person(w, &owner.tenant_id, &mia_id).await)
        .await
        .unwrap();
    state
        .run_write(async |w| leave_person(w, &owner.tenant_id, &nina.person_id).await)
        .await
        .unwrap();
    (mia_id, nina.person_id)
}

fn assert_restorer_and_mention_former(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    manifest: &Value,
    entry_key: &str,
    (mia_id, nina_id): (&str, &str),
) {
    let mia = find_export_person(&manifest["people"], mia_id);
    assert_eq!(mia["name"], "Mia Restorer");
    assert_eq!(mia["former"], true);
    let nina = find_export_person(&manifest["people"], nina_id);
    assert_eq!(nina["name"], "Nina Mention");
    assert_eq!(nina["former"], true);
    let entry = manifest["spaces"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["key"].as_str() == Some(entry_key))
        .unwrap();
    let md = zip_text(zip, entry["path"].as_str().unwrap());
    assert!(
        md.contains("restored by Mia Restorer · former member from v1"),
        "{md}"
    );
}

async fn seed_erased_goal_offer(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
    to: &Caller,
) -> String {
    let mut terms = goal_input();
    terms.title = "Erased Goal Title".into();
    terms.offer_to = Some(to.person_id().into());
    let goal = state
        .run_write(async |w| set_goal(w, owner, SPACE, terms).await)
        .await
        .unwrap();
    let req_id = list_person_requests(
        state,
        owner,
        SPACE,
        page(),
        PersonRequestFilters::new(None, None).unwrap(),
    )
    .await
    .unwrap()
    .items
    .into_iter()
    .find(|item| item.kind == "ownership")
    .unwrap()
    .id;
    let tx = begin_write(&store.fixture.database).await;
    erase(
        &tx,
        &export_registry(),
        &[Erasure {
            covers_record: None,
            scope: Scope {
                kind: ScopeKind::Record,
                id: goal.id,
            },
            tenant_id: Some(Uuid::parse_str(&owner.tenant_id).unwrap()),
            space_id: Some(goal.space.id),
            cause: ErasureCause::Deletion,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    req_id
}

fn assert_erased_goal_omitted(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    manifest: &Value,
    request_id: &str,
) {
    let item = manifest["spaces"][0]["requests"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"].as_str() == Some(request_id))
        .unwrap();
    assert_eq!(item["title"], "ownership");
    let req_json = zip_json(zip, item["path"].as_str().unwrap());
    let req_md = zip_text(zip, item["markdown_path"].as_str().unwrap());
    assert_eq!(req_json["title"], "ownership");
    assert!(!req_md.contains("Erased Goal Title"), "{req_md}");
}

async fn seed_former_goal(state: &LibraryState, owner: &Caller, agent: &Caller) -> Goal {
    let mut input = goal_input();
    input.title = "Former sponsor plan".into();
    let goal = state
        .run_write(async |w| set_goal(w, owner, SPACE, input).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: &goal.key,
    };
    state
        .run_write(async |w| pursue_goal(w, agent, target).await)
        .await
        .unwrap();
    goal
}

fn assert_former_goal(
    zip: &mut ZipArchive<Cursor<Vec<u8>>>,
    manifest: &Value,
    goal: &Goal,
    ana_old_id: &str,
) {
    let item = manifest["spaces"][0]["goals"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == goal.id.to_string())
        .unwrap();
    let data = zip_json(zip, item["path"].as_str().unwrap());
    let md = zip_text(zip, item["markdown_path"].as_str().unwrap());
    assert!(md.contains("Ana Ruiz · former member"), "{md}");
    let person = data["people"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["id"].as_str() == Some(ana_old_id))
        .unwrap();
    assert_eq!(person["name"], "Ana Ruiz");
    assert_eq!(person["former"], true);
}

#[tokio::test]
async fn org_export_marks_former_member_and_keeps_ids_beside_same_name_account() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let state = fresh_state(store, Gates::default());
        let mut owner = browser(&f.person);
        owner.org_role = Some(OrgRole::Admin);
        let ana_old = add_named_member(&state, &owner, "Ana Ruiz", "ana-old").await;
        let sam_left = add_named_member(&state, &owner, "Sam Patel", "sam-left").await;
        let entry_key = create_release_entry(&state, &owner).await;
        let (mia_id, nina_id) = seed_former_restorer_and_mention(&state, &owner, &entry_key).await;
        let comments = vec![
            add_entry_comment(&state, &ana_old, &entry_key, "Old Ana note").await,
            add_entry_comment(&state, &sam_left, &entry_key, "Sam note").await,
        ];
        let ana_old_agent = f.agent_named(&ana_old, "Old Quill").await;
        f.join_agent(&ana_old_agent, SPACE).await;
        let task_old = new_task(&state, &ana_old_agent, "Old Ana plan").await;
        finish_old_task(&state, &ana_old_agent, &task_old).await;
        let request_id = seed_draft_request(&state, &ana_old).await;
        let former_goal = seed_former_goal(&state, &owner, &ana_old_agent).await;
        let erased_goal_req_id = seed_erased_goal_offer(store, &state, &owner, &sam_left).await;
        state
            .run_write(async |w| remove_person_as(w, &owner, &ana_old.person_id).await)
            .await
            .unwrap();
        state
            .run_write(async |w| leave_person(w, &owner.tenant_id, &sam_left.person_id).await)
            .await
            .unwrap();
        let ana_new = add_named_member(&state, &owner, "Ana Ruiz", "ana-new").await;
        let ana_new_agent = f.agent_named(&ana_new, "New Quill").await;
        f.join_agent(&ana_new_agent, SPACE).await;
        let task_new = new_task(&state, &ana_new_agent, "New Ana plan").await;
        let export = build_export(store, &state, &owner, ExportScope::Namespace).await;
        let content =
            read_export_content(&state, &store.streams, &owner, &export.id.to_string(), None)
                .await
                .unwrap();
        let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
        let manifest = zip_json(&mut zip, "manifest.json");
        let refs = FormerExportRefs {
            ana_old: &ana_old.person_id,
            sam_left: &sam_left.person_id,
            ana_new: &ana_new.person_id,
            old_task_key: &task_old.key,
            new_task_key: &task_new.key,
            request_id: &request_id,
            comments: &comments,
        };
        assert_manifest_and_tasks_former(&mut zip, &manifest, &refs);
        assert_request_and_comments_former(&mut zip, &manifest, &refs);
        assert_restorer_and_mention_former(&mut zip, &manifest, &entry_key, (&mia_id, &nina_id));
        assert_former_goal(&mut zip, &manifest, &former_goal, &ana_old.person_id);
        assert_erased_goal_omitted(&mut zip, &manifest, &erased_goal_req_id);
    })
    .await;
}

async fn add_stepped_in_contributor(
    state: &LibraryState,
    owner: &Caller,
    username: &str,
    name: &str,
) -> Caller {
    let id = Uuid::now_v7().to_string();
    state
        .run_write(async |w| {
            add_person(
                w,
                &owner.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new(username.into(), name.into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(state, owner, SPACE, username, SpaceRole::Contributor)
        .await
        .unwrap();
    Caller {
        person_id: id,
        ..owner.clone()
    }
}

async fn seed_erased_task_knowledge_proposal(
    f: &Fixture,
    state: &LibraryState,
    owner: &Caller,
    task: &CreatedTask,
) -> (String, String, String) {
    let proposed = state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &f.agent,
                PersonRequestSource::Task(super::helpers::target(task)),
                vec![PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Erased export guide".into(),
                        None,
                        "Summary".into(),
                        "Body".into(),
                    )
                    .unwrap(),
                    rationale: Some("Improve the guide".into()),
                }],
            )
            .await
        })
        .await
        .unwrap()
        .remove(0)
        .person_request;
    let proposal = &proposed.details.proposals[0];
    let approved =
        super::person_requests::approve(state, owner, &proposal.id, proposal.hash.clone())
            .await
            .unwrap();
    let entry_key = approved.details.proposals[0].target.key.clone().unwrap();
    (
        entry_key,
        proposal.proposed_title.clone(),
        proposed.details.id,
    )
}

async fn seed_former_decider_answer(
    f: &Fixture,
    state: &LibraryState,
    owner: &Caller,
    dan: &Caller,
    task: &CreatedTask,
) -> String {
    let dan_q = state
        .run_write(async |write| {
            ask_question(
                write,
                &f.agent,
                SPACE,
                AskQuestion::builder()
                    .to(dan.person_id.clone())
                    .question("Who signs off?")
                    .task_id(Some(task.task_id.clone()))
                    .wait(false)
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .request
        .details
        .id;
    state
        .run_write(async |write| {
            answer_request(
                write,
                dan,
                SPACE,
                &dan_q,
                RequestAnswer::builder()
                    .text(Some("Ship it".into()))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| leave_person(write, &owner.tenant_id, &dan.person_id).await)
        .await
        .unwrap();
    dan_q
}

async fn seed_stepped_in_suggestions(
    f: &Fixture,
    state: &LibraryState,
    cara: &Caller,
    owner: &Caller,
    task: &CreatedTask,
) -> String {
    let sent = super::suggestions::send(state, cara, task, "Use smaller batches").await;
    let declined = super::suggestions::send(state, owner, task, "Discard this advice").await;
    deliver_ordinary_arrivals(state, &f.agent).await.unwrap();
    let cp = super::helpers::append(state, &f.agent, task, "Used the advice").await;
    state
        .run_write(async |write| {
            lorebay_core::address_suggestion(
                write,
                &f.agent,
                lorebay_core::SuggestionTarget {
                    path_space: Some(SPACE),
                    suggestion_id: &sent.id,
                },
                lorebay_core::AddressSuggestionInput::builder()
                    .by(cp.checkpoint.id)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| {
            lorebay_core::decline_suggestion(
                write,
                &f.agent,
                lorebay_core::SuggestionTarget {
                    path_space: Some(SPACE),
                    suggestion_id: &declined.id,
                },
                lorebay_core::DeclineSuggestionInput::builder()
                    .reason("Keep the data")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    sent.id
}

async fn seed_export_stepped_in(
    store: &StoreFixture,
    state: &LibraryState,
    owner: &Caller,
) -> SeededExportSteppedIn {
    let f = &store.fixture;
    lorebay_core::record_agent_call(state, &f.agent)
        .await
        .unwrap();
    let cara = add_stepped_in_contributor(state, owner, "cara", "Cara").await;
    let dan = add_stepped_in_contributor(state, owner, "dan", "Dan").await;
    let task = super::helpers::new_task(state, &f.agent, "People guided the result").await;
    let sent_id = seed_stepped_in_suggestions(f, state, &cara, owner, &task).await;
    state
        .run_write(async |write| leave_person(write, &owner.tenant_id, &cara.person_id).await)
        .await
        .unwrap();
    let (entry_key, title, _) = seed_erased_task_knowledge_proposal(f, state, owner, &task).await;
    let dan_q = seed_former_decider_answer(f, state, owner, &dan, &task).await;
    let answer = super::suggestions::finish_with_person_answer(f, state, &task, &f.agent).await;
    state
        .run_write(async |write| {
            lorebay_core::erase_knowledge(
                write,
                owner,
                SPACE,
                lorebay_core::EraseKnowledgeInput {
                    version: None,
                    target: Some(KnowledgeTarget::from_reference(entry_key).unwrap()),
                    proposal: None,
                    confirm: true,
                    name: Some(title),
                },
            )
            .await
        })
        .await
        .unwrap();
    SeededExportSteppedIn {
        task,
        sent_id,
        answer,
        dan_q,
        cara_id: cara.person_id,
        dan_id: dan.person_id,
    }
}

struct SeededExportSteppedIn {
    task: CreatedTask,
    sent_id: String,
    answer: String,
    dan_q: String,
    cara_id: String,
    dan_id: String,
}

async fn assert_export_stepped_in(store: &StoreFixture, owner: &Caller) {
    let state = fresh_state(
        store,
        Gates {
            surfaces: vec![lorebay_core::SUGGESTIONS_SURFACE],
            personal_context_erasure: Some(store.fixture.personal_context_erasure.clone()),
            ..Gates::default()
        },
    );
    let SeededExportSteppedIn {
        task,
        sent_id,
        answer,
        dan_q,
        cara_id,
        dan_id,
    } = seed_export_stepped_in(store, &state, owner).await;
    let export = build_export(store, &state, owner, ExportScope::Space(SPACE)).await;
    let content = read_export_content(&state, &store.streams, owner, &export.id.to_string(), None)
        .await
        .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await)).unwrap();
    let data = zip_json(&mut zip, &format!("tasks/{}.json", task.key));
    let manifest = zip_json(&mut zip, "manifest.json");
    assert_eq!(data["task"]["stepped_in"]["suggestions"][0]["id"], sent_id);
    assert_eq!(
        data["task"]["stepped_in"]["suggestions"][0]["author"]["former"],
        true
    );
    assert_eq!(
        data["task"]["stepped_in"]["suggestions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let answers = data["task"]["stepped_in"]["answers"].as_array().unwrap();
    assert_eq!(answers.len(), 2);
    assert_eq!(answers[0]["id"], dan_q);
    assert_eq!(answers[1]["id"], answer);
    for people in [&data["people"], &manifest["people"]] {
        let list = people.as_array().unwrap();
        assert!(
            list.iter()
                .any(|p| p["id"] == cara_id && p["former"] == true),
            "{people}"
        );
        assert!(
            list.iter()
                .any(|p| p["id"] == dan_id && p["former"] == true),
            "{people}"
        );
    }
    assert_export_stepped_in_markdown(&mut zip, &task.key);
}

fn assert_export_stepped_in_markdown(zip: &mut ZipArchive<Cursor<Vec<u8>>>, key: &str) {
    let mut md = String::new();
    zip.by_name(&format!("tasks/{key}.md"))
        .unwrap()
        .read_to_string(&mut md)
        .unwrap();
    let section = md.split("## Where people stepped in").nth(1).unwrap();
    assert!(
        section.contains("Use smaller batches")
            && section.contains("Cara · former member")
            && section.contains("checkpoint"),
        "{md}"
    );
    assert!(section.contains("Use the private route"), "{md}");
    assert!(section.contains("Dan · former member"), "{md}");
    assert!(!section.contains("Discard this advice"), "{md}");
    assert!(!section.contains(": \n"), "{md}");
}

#[tokio::test]
async fn space_export_keeps_wrapped_check_linked_approval_values() {
    with_local_blob_stores(async |store| {
        store.fixture.space().await;
        let state = fresh_state(store, Gates::default());
        let owner = browser(&store.fixture.person);
        let agent = &store.fixture.agent;
        let goal = state
            .run_write(async |write| set_goal(write, &owner, SPACE, goal_input()).await)
            .await
            .unwrap();
        let goal_target = PursuitTarget {
            path_space: Some(SPACE),
            goal_id: &goal.key,
        };
        state
            .run_write(async |write| pursue_goal(write, agent, goal_target).await)
            .await
            .unwrap();
        let task_input = NewTask::builder()
            .title(TaskTitle::try_from("Verify deploy region".to_owned()).unwrap())
            .goal(Some(goal.key.clone()))
            .build();
        let task = state
            .run_write(async |write| create_task(write, agent, SPACE, task_input).await)
            .await
            .unwrap();
        state
            .run_write(async |write| claim_task(write, agent, target(&task)).await)
            .await
            .unwrap();
        let check_id = goal.terms.checks[0].id;
        let approval: AskApproval = serde_json::from_value(serde_json::json!({
            "to": owner.person_id,
            "task_id": task.task_id.expose(),
            "check": check_id.to_string(),
            "action": "Deploy region",
            "values": [{ "name": "Region", "value": "eu-west-1" }]
        }))
        .unwrap();
        let asked = state
            .run_write(async |write| ask_approval(write, agent, SPACE, approval).await)
            .await
            .unwrap()
            .request;
        let (data, markdown) = export_request_files(
            store,
            &state,
            &owner,
            ExportScope::Space(SPACE),
            &asked.details.id,
        )
        .await;
        assert!(markdown.contains("- Region: eu-west-1\n"), "{markdown}");
        assert_eq!(
            data["values"],
            serde_json::json!([{ "name": "Region", "value": "eu-west-1" }]),
            "{data}"
        );
    })
    .await;
}
