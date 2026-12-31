use crate::request_reads::RequestReadExt;
use std::env;
use std::fmt::Debug;
use std::sync::atomic::{AtomicU64, Ordering};

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::{
    ActorChannel, Caller, CreatedTask, DecisionInput, DeclineReason, DeclineTaskInput,
    DisplayNameChange, FileAt, Goal, KnowledgeChanges, KnowledgeTarget, KnowledgeWriteOutcome,
    LinkAddress, LinkText, NewAgentFileLink, NewKnowledgeEntry, NewSpace, OpenNoteInput,
    OpenNoteKind, PersonDetails, PersonRequestContent, PersonRequestRejection,
    PersonRequestRevision, PersonRequestSource, RequestAnswer, SpaceRole, StorePart, TaskChanges,
    TaskDeclineReason, TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, TaskState,
    TaskTarget, TenantKind, VerifiedAgentOutcome, VerifiedItemInput, VerifyTaskInput,
    VersionedKnowledgeTarget, add_person, add_space_member, answer_request, approve_person_request,
    ask_question, change_task, create_knowledge_entry, create_space, create_space_as_owner,
    decide_agent_join, decline_task, decode_task_id, delete_task, finish_task, link_agent_file,
    plan_task, put_agent_file_part, read_agent_admissions, read_person_request_by_proposal_id,
    read_space, read_task, reject_person_request, revise_person_request, set_goal,
    submit_person_request, verify_task,
};
use sea_orm::sea_query::{Expr, ExprTrait, InsertStatement, Query, SimpleExpr};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, SqlErr, StatementBuilder};
use serde_json::json;
use uuid::Uuid;

use super::agent_file_stores::support::body as store_body;
use super::goals;
use super::helpers::{
    Fixture, SPACE, append, change_space_member_role, complete, new_task, register, target, title,
    with_postgres, with_sqlite,
};
use super::isolation::other_tenant;

#[derive(DeriveIden)]
enum SpaceGoalProposalVersion {
    AuthorPersonId,
    RequestId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalPursuit {
    AgentId,
    CreatedAt,
    GoalId,
    Id,
    SpaceId,
    SponsorPersonId,
    StartedAt,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceGoalVerifier {
    AgentId,
    CreatedAt,
    GoalId,
    SpaceId,
    SponsorPersonId,
    Table,
    TenantId,
}

#[derive(Clone, Copy, DeriveIden)]
enum SpaceGoalFinding {
    CheckId,
    CreatedAt,
    Failures,
    GoalId,
    Id,
    Independent,
    Number,
    PersonId,
    RoundId,
    SetsState,
    State,
    Table,
    TenantId,
    Verdict,
    WordingVersion,
}

#[derive(DeriveIden)]
enum SpaceGoalRound {
    AgentId,
    CreatedAt,
    GoalId,
    Headline,
    Id,
    Number,
    PersonId,
    PursuitId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalRoundDecision {
    Choice,
    Number,
    Position,
    RoundId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalRoundFound {
    Position,
    RoundId,
    Table,
    TenantId,
    Words,
}

#[derive(DeriveIden)]
enum SpaceGoalPlan {
    AgentId,
    Base,
    CreatedAt,
    GoalId,
    Id,
    Number,
    PersonId,
    Reason,
    RoundCap,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalPlanMilestone {
    Name,
    Number,
    PlanId,
    Position,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalPlanMilestoneCheck {
    CheckId,
    Number,
    PlanId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalPlanItem {
    Brief,
    Created,
    FollowsUpId,
    ForPersonId,
    MilestoneNumber,
    PlanId,
    Position,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceGoalPlanItemCheck {
    CheckId,
    PlanId,
    Table,
    TaskId,
    TenantId,
    Verifies,
}

#[derive(DeriveIden)]
enum SpaceGoalPlanDrop {
    Outcome,
    PlanId,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
enum AgentDepartureNotice {
    ActorName,
    AgentId,
    AgentName,
    Cause,
    OccurredAt,
    SpaceId,
    SpaceName,
    SponsorName,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum Space {
    About,
    AgentOk,
    AgentRole,
    CreatedAt,
    Id,
    JoinCode,
    LinkToken,
    Name,
    NextAgentFileNumber,
    NextKnowledgeNumber,
    NextPersonRequestNumber,
    NextTaskNumber,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceAgentFile {
    AgentId,
    CompletedAt,
    CreatedAt,
    FileName,
    Id,
    LinkAddress,
    LinkToken,
    Number,
    RecordedForPersonId,
    SpaceId,
    Summary,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceAgentFileVersion {
    FileId,
    Table,
    TaskId,
}

#[derive(DeriveIden)]
enum SpaceCheckpoint {
    AgentId,
    Chapter,
    CreatedAt,
    Headline,
    Id,
    Table,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceSlug {
    CreatedAt,
    RetainedAt,
    Slug,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceTask {
    AgentId,
    CancelCode,
    CancelOf,
    CancelWords,
    CheckpointCount,
    CreatedAt,
    EndedAt,
    GoalId,
    Holder,
    Id,
    LastActivityAt,
    LastHolderWriteAt,
    LinkToken,
    Number,
    ParentId,
    PersonId,
    PlannerPersonId,
    Quiet,
    RandomId,
    ResultRevision,
    ResultVersion,
    SpaceId,
    StartedAt,
    State,
    StateChangedAt,
    StateChangedBy,
    StateReason,
    Table,
    TenantId,
    Title,
}

#[derive(Clone, Copy, DeriveIden)]
enum SpaceTaskResult {
    AgentId,
    CheckpointId,
    CreatedAt,
    Headline,
    Id,
    NoReviewerYet,
    PersonId,
    Table,
    TaskId,
    TenantId,
    UpdatedAt,
    Version,
}

#[derive(DeriveIden)]
enum SpaceTaskResultDecision {
    CheckpointId,
    Choice,
    CreatedAt,
    Id,
    Number,
    Table,
    TaskResultId,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceTaskResultDeliverable {
    CreatedAt,
    FileId,
    FileNumber,
    Id,
    Position,
    Role,
    Table,
    TaskResultId,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceTaskResultOpenNote {
    CheckpointId,
    CreatedAt,
    Id,
    Kind,
    Number,
    Table,
    TaskResultId,
    TenantId,
    Text,
}

#[derive(DeriveIden)]
enum SpaceTaskVerdict {
    CreatedAt,
    DecidedBy,
    DecidedChannel,
    DeclineOfTaskId,
    DeclineReason,
    Id,
    OwnParty,
    Sequence,
    SpaceId,
    Table,
    TaskResultId,
    TenantId,
    UpdatedAt,
    Verdict,
}

#[derive(DeriveIden)]
enum SpaceTaskVerifiedItem {
    AgentOutcome,
    CheckpointId,
    CreatedAt,
    Id,
    Number,
    Table,
    TaskResultId,
    TenantId,
    What,
}

#[derive(DeriveIden)]
enum SpaceTaskVerifiedOutcome {
    CreatedAt,
    Id,
    Independent,
    Pass,
    PersonId,
    Sequence,
    Table,
    TenantId,
    VerifiedItemId,
}

#[derive(DeriveIden)]
enum AgentArrival {
    Acknowledged,
    ActorPersonId,
    AgentId,
    CreatedAt,
    Id,
    Kind,
    PersonId,
    RequestId,
    Route,
    Seq,
    SpaceId,
    Table,
    TargetSessionKey,
    TargetSignInId,
    TaskId,
    TenantId,
}

#[derive(DeriveIden)]
enum Member {
    AccountId,
    AgentId,
    ContextRevision,
    CreatedAt,
    Id,
    OwnRole,
    Role,
    SpaceId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceAgentApproval {
    CreatedAt,
    DecidedAt,
    DecidedBy,
    Id,
    MemberId,
    Origin,
    PersonId,
    RequestId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceKnowledge {
    CreatedAt,
    Id,
    LatestVersion,
    LinkToken,
    Number,
    Path,
    PathKey,
    Rule,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceKnowledgeProposal {
    Action,
    ClearDisplayName,
    CreatedAt,
    DecidedAt,
    DecidedBy,
    DeclineDuplicateOf,
    DeclineReason,
    HeldEdit,
    HeldEditBy,
    Id,
    KnowledgeId,
    NewContent,
    NewPath,
    NewSummary,
    RequestId,
    RequestedBy,
    RevisedAt,
    RevisedBy,
    Revision,
    SpaceId,
    Status,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceKnowledgeVersion {
    AppliedBy,
    Content,
    CreatedAt,
    Id,
    Kind,
    KnowledgeId,
    Path,
    PathKey,
    PersonRequestId,
    Rule,
    Summary,
    Table,
    TenantId,
    Version,
}

#[derive(DeriveIden)]
enum SpacePersonRequest {
    Blocking,
    CreatedAt,
    DecidedAt,
    DecidedBy,
    FromTaskId,
    Id,
    Kind,
    LinkToken,
    Number,
    OpenTaskId,
    RequestedBy,
    SpaceId,
    Status,
    Table,
    TargetVersion,
    TenantId,
    WaitsOn,
}

#[derive(DeriveIden)]
enum SpaceRequestAssignment {
    Cause,
    CreatedAt,
    FromPersonId,
    Id,
    RequestId,
    Table,
    TenantId,
    ToPersonId,
}

#[derive(DeriveIden)]
enum SpaceHold {
    CreatedAt,
    DbStartedAt,
    Id,
    Reason,
    SetAt,
    SpaceId,
    StartedAt,
    Table,
    TenantId,
    UpdatedAt,
    Values,
}

#[derive(DeriveIden)]
enum SpaceRequestAttachmentSpan {
    AttachedAt,
    DbAttachedAt,
    Id,
    RequestId,
    SpaceId,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum SpaceRequestHold {
    AppCreatedAt,
    BeatenBy,
    Channel,
    CreatedAt,
    DeadlineAt,
    HolderPersonId,
    Id,
    Kind,
    OptionId,
    RequestId,
    ResumeLeaseMs,
    SpaceId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

#[derive(DeriveIden)]
enum SpaceRequestRotation {
    CreatedAt,
    LastJoinedAt,
    LastPersonId,
    SpaceId,
    Table,
    TenantId,
    UpdatedAt,
}

struct MkrRefs {
    now: DateTime<FixedOffset>,
    tenant_a: Uuid,
    space_a: Uuid,
    space_a_empty: Uuid,
    space_b: Uuid,
    space_b_empty: Uuid,
    person_a: Uuid,
    person_a2: Uuid,
    person_b: Uuid,
    task_a: SimpleExpr,
    task_a_del: SimpleExpr,
    task_b_idle: SimpleExpr,
    entry_a_pub: Uuid,
    entry_a_pub2: Uuid,
    entry_b_pub: Uuid,
    req_a_pending: Uuid,
    req_a_resolved: Uuid,
    req_a_hold: Uuid,
    req_a_approved: Uuid,
    req_a_join: Uuid,
    req_a_handoff: Uuid,
    req_b_unheld: Uuid,
    prop_a: Uuid,
    arrival_a: Uuid,
}

struct Tenants {
    now: DateTime<FixedOffset>,
    space_a: Uuid,
    space_b: Uuid,
    tenant_a: Uuid,
    tenant_b: Uuid,
}

struct TaskFileRefs {
    agent_a: Uuid,
    agent_b: Uuid,
    cp_a: Uuid,
    check_a: Uuid,
    check_b: Uuid,
    cp_b: Uuid,
    file_a: Uuid,
    file_b: Uuid,
    file_cascade: Uuid,
    goal_a: Uuid,
    goal_a2: Uuid,
    goal_b: Uuid,
    item_a: Uuid,
    item_b: Uuid,
    link_a: Uuid,
    now: DateTime<FixedOffset>,
    person_a: Uuid,
    person_b: Uuid,
    space_a: Uuid,
    space_a2: Uuid,
    space_b: Uuid,
    tenant_a: Uuid,
    tenant_b: Uuid,
}

#[tokio::test]
async fn space_composite_foreign_keys_refuse_cross_tenant_links() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| verify_composite_foreign_keys(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(verify_composite_foreign_keys).await;
    }
}

#[tokio::test]
async fn task_and_file_composite_foreign_keys_refuse_cross_tenant_links() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| verify_task_and_file_foreign_keys(fixture).await).await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(verify_task_and_file_foreign_keys).await;
    }
}

async fn verify_task_and_file_foreign_keys(fixture: &Fixture) {
    let refs = seed_task_and_file_refs(fixture).await;
    verify_goal_change_version_links(fixture, &refs).await;
    verify_task_and_file_updates_and_no_action(fixture, &refs).await;
    verify_task_and_file_inserts(fixture, &refs).await;
    verify_verdict_foreign_keys_and_delete(fixture, &refs).await;
}

async fn seed_task_and_file_refs(fixture: &Fixture) -> TaskFileRefs {
    fixture.space().await;
    let other = other_tenant(fixture).await;
    let other_agent = fixture.agent_named(&other, "Other Scout").await;
    let space_a = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap()
        .id
        .parse()
        .unwrap();
    let space_b = read_space(&fixture.state, &other, SPACE)
        .await
        .unwrap()
        .id
        .parse()
        .unwrap();
    let space_a2 = seed_second_space_and_task(fixture).await;
    let (cp_a, file_a, link_a, item_a) = seed_completed_task(
        fixture,
        (&fixture.person, &fixture.agent),
        SPACE,
        true,
        "Task A",
    )
    .await;
    let (cp_b, file_b, _, item_b) =
        seed_completed_task(fixture, (&other, &other_agent), SPACE, false, "Task B").await;
    let _clean = fixture.task("Clean A").await;
    let file_cascade = seed_cascade_task(fixture).await;
    let cascade_cp = fixture.task("Cascade CP A").await;
    append(&fixture.state, &fixture.agent, &cascade_cp, "Cascade CP").await;
    let goal_a = seed_goal(fixture, &fixture.person, SPACE).await;
    let goal_a2 = seed_goal(fixture, &fixture.person, "second").await.id;
    let goal_b = seed_goal(fixture, &other, SPACE).await;
    TaskFileRefs {
        agent_a: fixture.agent.agent.as_ref().unwrap().id.parse().unwrap(),
        agent_b: other_agent.agent.as_ref().unwrap().id.parse().unwrap(),
        check_a: goal_a.terms.checks[0].id,
        check_b: goal_b.terms.checks[0].id,
        cp_a,
        cp_b,
        file_a: file_a.parse().unwrap(),
        file_b: file_b.parse().unwrap(),
        file_cascade,
        goal_a: goal_a.id,
        goal_a2,
        goal_b: goal_b.id,
        item_a,
        item_b,
        link_a: link_a.unwrap(),
        now: Utc::now().fixed_offset(),
        person_a: fixture.person.person_id.parse().unwrap(),
        person_b: other.person_id.parse().unwrap(),
        space_a,
        space_a2,
        space_b,
        tenant_a: fixture.person.tenant_id.parse().unwrap(),
        tenant_b: other.tenant_id.parse().unwrap(),
    }
}

async fn seed_goal(fixture: &Fixture, caller: &Caller, space: &str) -> Goal {
    fixture
        .state
        .run_write(async |write| set_goal(write, caller, space, goals::input()).await)
        .await
        .unwrap()
}

async fn seed_cascade_task(fixture: &Fixture) -> Uuid {
    let cascade = fixture.task("Cascade A").await;
    upload_and_complete(fixture, &fixture.agent, &cascade)
        .await
        .parse()
        .unwrap()
}

async fn seed_second_space_and_task(fixture: &Fixture) -> Uuid {
    let second = fixture
        .state
        .run_write(async |write| {
            create_space(
                write,
                &fixture.person,
                NewSpace::new("Second".to_owned(), None).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    fixture.join_agent(&fixture.agent, "second").await;
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::create_task(write, &fixture.agent, "second", title("Space A2 task")).await
        })
        .await
        .unwrap();
    second.0.id.parse().unwrap()
}

async fn seed_completed_task(
    fixture: &Fixture,
    (person, agent): (&Caller, &Caller),
    space: &str,
    with_child_and_link: bool,
    task_title: &str,
) -> (Uuid, String, Option<Uuid>, Uuid) {
    let task = new_task(&fixture.state, agent, task_title).await;
    let cp = append(&fixture.state, agent, &task, "Checkpoint 1").await;
    let file_id = upload_and_complete(fixture, agent, &task).await;
    let link_id = if with_child_and_link {
        Some(seed_child_and_link(fixture, agent, space, &task).await)
    } else {
        None
    };
    let item_id = finish_and_verify_seeded_task(fixture, (person, agent), &task).await;
    (cp.checkpoint.id.parse().unwrap(), file_id, link_id, item_id)
}

async fn upload_and_complete(fixture: &Fixture, agent: &Caller, task: &CreatedTask) -> String {
    let uploaded = register(&fixture.state, &fixture.streams, agent, task).await;
    put_agent_file_part(
        &fixture.state,
        &fixture.streams,
        agent,
        StorePart {
            at: FileAt {
                space: SPACE,
                file: &uploaded.file_id,
            },
            store: &uploaded.id,
            offset: 0,
        },
        store_body(b"result".to_vec()),
    )
    .await
    .unwrap();
    complete(
        &fixture.state,
        &fixture.streams,
        agent,
        target(task),
        &uploaded.id,
    )
    .await
    .unwrap();
    uploaded.file_id
}

async fn seed_child_and_link(
    fixture: &Fixture,
    agent: &Caller,
    space: &str,
    task: &CreatedTask,
) -> Uuid {
    let linked = fixture
        .state
        .run_write(async |write| {
            link_agent_file(
                write,
                agent,
                target(task),
                NewAgentFileLink::builder()
                    .address(LinkAddress::try_from("https://example.com/ref".to_owned()).unwrap())
                    .title(Some(LinkText::try_from("Ref".to_owned()).unwrap()))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                agent,
                space,
                task.task_id.expose(),
                title("Planned A"),
            )
            .await
        })
        .await
        .unwrap();
    linked.file.id.parse().unwrap()
}

fn sample_result_draft() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Summary".to_owned()))
            .decisions(vec![DecisionInput::builder().choice("Choice 1").build()])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Check 1")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
            ])
            .open(vec![
                OpenNoteInput::builder()
                    .kind(OpenNoteKind::Note)
                    .text("Note 1")
                    .build(),
            ])
            .build(),
    )
    .unwrap()
}

async fn finish_seeded_task(fixture: &Fixture, agent: &Caller, task: &CreatedTask) {
    let draft = sample_result_draft();
    fixture
        .state
        .run_write(async |write| {
            change_task(
                write,
                agent,
                target(task),
                TaskChanges {
                    title: None,
                    state: Some(TaskState::Working),
                    result: Some(draft),
                    goal: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            finish_task(
                write,
                agent,
                target(task),
                TaskFinishInput {
                    spend: None,
                    title: None,
                    result: None,
                    review: None,
                    reviewer: None,
                    ending: TaskEnding::Done,
                },
            )
            .await
        })
        .await
        .unwrap();
}

async fn finish_and_verify_seeded_task(
    fixture: &Fixture,
    (person, agent): (&Caller, &Caller),
    task: &CreatedTask,
) -> Uuid {
    finish_seeded_task(fixture, agent, task).await;
    fixture
        .state
        .run_write(async |write| {
            verify_task(
                write,
                person,
                target(task),
                "V-1",
                VerifyTaskInput::builder().pass(true).build(),
            )
            .await
        })
        .await
        .unwrap()
        .item_id
}

async fn verify_task_and_file_updates_and_no_action(fixture: &Fixture, refs: &TaskFileRefs) {
    verify_task_updates(fixture, refs).await;
    verify_result_updates(fixture, refs).await;
    verify_outcome_updates(fixture, refs).await;
    verify_decision_and_open_note_updates(fixture, refs).await;
    verify_file_updates(fixture, refs).await;
    verify_no_action_delete(fixture, refs).await;
}

async fn verify_task_updates(fixture: &Fixture, refs: &TaskFileRefs) {
    let cases = [
        (
            "space_task cross-tenant space_id update",
            SpaceTask::SpaceId,
            SimpleExpr::Value(refs.space_b.into()),
            3_i64,
        ),
        (
            "space_task cross-tenant person_id update",
            SpaceTask::PersonId,
            SimpleExpr::Value(refs.person_b.into()),
            1_i64,
        ),
        (
            "space_task cross-tenant planner_person_id update",
            SpaceTask::PlannerPersonId,
            SimpleExpr::Value(refs.person_b.into()),
            2_i64,
        ),
        (
            "space_task cross-tenant state_changed_by update",
            SpaceTask::StateChangedBy,
            SimpleExpr::Value(refs.person_b.into()),
            1_i64,
        ),
        (
            "space_task cross-tenant goal_id update",
            SpaceTask::GoalId,
            SimpleExpr::Value(refs.goal_b.into()),
            1_i64,
        ),
        (
            "space_task same-tenant cross-space goal_id update",
            SpaceTask::GoalId,
            SimpleExpr::Value(refs.goal_a2.into()),
            1_i64,
        ),
    ];
    verify_task_column_updates(fixture, refs, cases.into()).await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceCheckpoint::Table)
            .value(SpaceCheckpoint::TaskId, task_id_expr(refs.space_b, 1))
            .value(SpaceCheckpoint::Chapter, 99_i64)
            .and_where(Expr::col(SpaceCheckpoint::Id).eq(refs.cp_a)),
        "space_checkpoint cross-tenant task_id update",
    )
    .await;
}

async fn verify_task_column_updates(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    cases: Vec<(&'static str, SpaceTask, SimpleExpr, i64)>,
) {
    for (label, column, value, number) in cases {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceTask::Table)
                .value(column, value)
                .and_where(Expr::col(SpaceTask::SpaceId).eq(refs.space_a))
                .and_where(Expr::col(SpaceTask::Number).eq(number)),
            label,
        )
        .await;
    }
}

async fn verify_result_updates(fixture: &Fixture, refs: &TaskFileRefs) {
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResult::Table)
            .value(SpaceTaskResult::TaskId, task_id_expr(refs.space_b, 1))
            .value(SpaceTaskResult::Version, 99_i64)
            .and_where(Expr::col(SpaceTaskResult::TaskId).eq(task_id_expr(refs.space_a, 1))),
        "space_task_result cross-tenant task_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResult::Table)
            .value(SpaceTaskResult::PersonId, refs.person_b)
            .and_where(Expr::col(SpaceTaskResult::TaskId).eq(task_id_expr(refs.space_a, 1))),
        "space_task_result cross-tenant person_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResult::Table)
            .value(SpaceTaskResult::Version, 0_i64)
            .value(SpaceTaskResult::CheckpointId, refs.cp_b)
            .and_where(Expr::col(SpaceTaskResult::TaskId).eq(task_id_expr(refs.space_a, 1))),
        "space_task_result cross-tenant checkpoint_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskVerifiedItem::Table)
            .value(
                SpaceTaskVerifiedItem::TaskResultId,
                result_id_expr(refs.space_b, 1, 1),
            )
            .value(SpaceTaskVerifiedItem::Number, 99_i64)
            .and_where(Expr::col(SpaceTaskVerifiedItem::Id).eq(refs.item_a)),
        "space_task_verified_item cross-tenant task_result_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskVerifiedItem::Table)
            .value(SpaceTaskVerifiedItem::CheckpointId, refs.cp_b)
            .and_where(Expr::col(SpaceTaskVerifiedItem::Id).eq(refs.item_a)),
        "space_task_verified_item cross-tenant checkpoint_id update",
    )
    .await;
}

async fn verify_outcome_updates(fixture: &Fixture, refs: &TaskFileRefs) {
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskVerifiedOutcome::Table)
            .value(SpaceTaskVerifiedOutcome::VerifiedItemId, refs.item_b)
            .value(SpaceTaskVerifiedOutcome::Sequence, 99_i64)
            .and_where(Expr::col(SpaceTaskVerifiedOutcome::VerifiedItemId).eq(refs.item_a)),
        "space_task_verified_outcome cross-tenant verified_item_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskVerifiedOutcome::Table)
            .value(SpaceTaskVerifiedOutcome::PersonId, refs.person_b)
            .and_where(Expr::col(SpaceTaskVerifiedOutcome::VerifiedItemId).eq(refs.item_a)),
        "space_task_verified_outcome cross-tenant person_id update",
    )
    .await;
}

async fn verify_decision_and_open_note_updates(fixture: &Fixture, refs: &TaskFileRefs) {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let res_b = result_id_expr(refs.space_b, 1, 1);
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResultDecision::Table)
            .value(SpaceTaskResultDecision::TaskResultId, res_b.clone())
            .value(SpaceTaskResultDecision::Number, 99_i64)
            .and_where(Expr::col(SpaceTaskResultDecision::TaskResultId).eq(res_a.clone())),
        "space_task_result_decision cross-tenant task_result_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResultDecision::Table)
            .value(SpaceTaskResultDecision::CheckpointId, refs.cp_b)
            .and_where(Expr::col(SpaceTaskResultDecision::TaskResultId).eq(res_a.clone())),
        "space_task_result_decision cross-tenant checkpoint_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResultOpenNote::Table)
            .value(SpaceTaskResultOpenNote::TaskResultId, res_b)
            .value(SpaceTaskResultOpenNote::Number, 99_i64)
            .and_where(Expr::col(SpaceTaskResultOpenNote::TaskResultId).eq(res_a.clone())),
        "space_task_result_open_note cross-tenant task_result_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResultOpenNote::Table)
            .value(SpaceTaskResultOpenNote::CheckpointId, refs.cp_b)
            .and_where(Expr::col(SpaceTaskResultOpenNote::TaskResultId).eq(res_a)),
        "space_task_result_open_note cross-tenant checkpoint_id update",
    )
    .await;
}

async fn verify_file_updates(fixture: &Fixture, refs: &TaskFileRefs) {
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceAgentFileVersion::Table)
            .value(SpaceAgentFileVersion::TaskId, task_id_expr(refs.space_a, 2))
            .and_where(Expr::col(SpaceAgentFileVersion::FileId).eq(refs.file_a)),
        "space_agent_file_version same-space wrong-task update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceAgentFile::Table)
            .value(SpaceAgentFile::RecordedForPersonId, refs.person_b)
            .and_where(Expr::col(SpaceAgentFile::Id).eq(refs.link_a)),
        "space_agent_file cross-tenant recorded_for_person_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceAgentFile::Table)
            .value(SpaceAgentFile::SpaceId, refs.space_b)
            .value(SpaceAgentFile::TaskId, task_id_expr(refs.space_b, 1))
            .value(SpaceAgentFile::FileName, "cross-tenant-test.bin")
            .value(SpaceAgentFile::Number, 99_i64)
            .and_where(Expr::col(SpaceAgentFile::Id).eq(refs.file_cascade)),
        "space_agent_file cross-tenant (space_id, task_id) update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResultDeliverable::Table)
            .value(
                SpaceTaskResultDeliverable::TaskResultId,
                result_id_expr(refs.space_b, 1, 1),
            )
            .value(SpaceTaskResultDeliverable::Position, 99_i64)
            .value(SpaceTaskResultDeliverable::FileNumber, 99_i64)
            .and_where(Expr::col(SpaceTaskResultDeliverable::FileId).eq(refs.file_a)),
        "space_task_result_deliverable cross-tenant task_result_id update",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceTaskResultDeliverable::Table)
            .value(SpaceTaskResultDeliverable::FileId, refs.file_b)
            .and_where(Expr::col(SpaceTaskResultDeliverable::FileId).eq(refs.file_a)),
        "space_task_result_deliverable cross-tenant file_id update",
    )
    .await;
}

async fn verify_no_action_delete(fixture: &Fixture, refs: &TaskFileRefs) {
    for (label, number) in [
        (
            "raw DELETE FROM space_task with space_agent_file refused by ON DELETE NO ACTION",
            4_i64,
        ),
        (
            "raw DELETE FROM space_task with space_checkpoint refused by ON DELETE NO ACTION",
            5_i64,
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::delete()
                .from_table(SpaceTask::Table)
                .and_where(Expr::col(SpaceTask::SpaceId).eq(refs.space_a))
                .and_where(Expr::col(SpaceTask::Number).eq(number)),
            label,
        )
        .await;
    }
}

async fn verify_task_and_file_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    verify_task_inserts(fixture, refs).await;
    verify_checkpoint_inserts(fixture, refs).await;
    verify_task_result_inserts(fixture, refs).await;
    verify_verified_item_inserts(fixture, refs).await;
    verify_verified_outcome_inserts(fixture, refs).await;
    verify_decision_inserts(fixture, refs).await;
    verify_open_note_inserts(fixture, refs).await;
    verify_agent_file_inserts(fixture, refs).await;
    verify_deliverable_inserts(fixture, refs).await;
    let (pursuit_a, pursuit_b) = verify_pursuit_inserts(fixture, refs).await;
    let (round_a, round_b) = verify_round_inserts(fixture, refs, (pursuit_a, pursuit_b)).await;
    verify_round_decision_inserts(fixture, refs, (round_a, round_b)).await;
    verify_round_found_inserts(fixture, refs, (round_a, round_b)).await;
    verify_finding_inserts(fixture, refs, (round_a, round_b)).await;
    verify_verifier_inserts(fixture, refs).await;
    verify_goal_plan_tables(fixture, refs).await;
}

fn round_insert_statement(
    tenant_id: Uuid,
    (goal_id, pursuit_id, agent_id, sponsor): (Uuid, Uuid, Uuid, Uuid),
    number: i64,
    now: DateTime<FixedOffset>,
) -> (Uuid, InsertStatement) {
    use SpaceGoalRound::*;
    let id = Uuid::now_v7();
    let statement = Query::insert()
        .into_table(Table)
        .columns([
            Id, TenantId, GoalId, PursuitId, Number, Headline, AgentId, PersonId, CreatedAt,
        ])
        .values_panic([
            id.into(),
            tenant_id.into(),
            goal_id.into(),
            pursuit_id.into(),
            number.into(),
            "Foreign key check".into(),
            agent_id.into(),
            sponsor.into(),
            now.into(),
        ])
        .to_owned();
    (id, statement)
}

async fn verify_round_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (pursuit_a, pursuit_b): (Uuid, Uuid),
) -> (Uuid, Uuid) {
    let own = (refs.goal_a, pursuit_a, refs.person_a);
    let mut round_a = Uuid::nil();
    for (number, (label, (goal_id, pursuit_id, sponsor))) in [
        ("cross-tenant goal_id", (refs.goal_b, own.1, own.2)),
        ("cross-tenant pursuit_id", (own.0, pursuit_b, own.2)),
        (
            "cross-tenant sponsor_person_id",
            (own.0, own.1, refs.person_b),
        ),
        ("own round", own),
    ]
    .into_iter()
    .enumerate()
    {
        let (id, statement) = round_insert_statement(
            refs.tenant_a,
            (goal_id, pursuit_id, refs.agent_a, sponsor),
            i64::try_from(number + 1).unwrap(),
            refs.now,
        );
        let result = fixture.database.execute(&statement).await;
        if (goal_id, pursuit_id, sponsor) == own {
            result.unwrap();
            round_a = id;
        } else {
            assert_fk_error(result, &format!("space_goal_round {label} insert"));
        }
    }
    let (round_b, statement_b) = round_insert_statement(
        refs.tenant_b,
        (refs.goal_b, pursuit_b, refs.agent_b, refs.person_b),
        1,
        refs.now,
    );
    fixture.database.execute(&statement_b).await.unwrap();
    (round_a, round_b)
}

async fn verify_round_decision_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (round_a, round_b): (Uuid, Uuid),
) {
    use SpaceGoalRoundDecision::*;
    for (number, (label, round_id)) in [
        ("cross-tenant round_id", round_b),
        ("own round_id", round_a),
    ]
    .into_iter()
    .enumerate()
    {
        let statement = Query::insert()
            .into_table(Table)
            .columns([RoundId, Position, TenantId, Choice, SpaceId, Number])
            .values_panic([
                round_id.into(),
                i32::try_from(number).unwrap().into(),
                refs.tenant_a.into(),
                "Ship now".into(),
                refs.space_a.into(),
                (number as i64 + 1).into(),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if round_id == round_a {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_round_decision {label} insert"));
        }
    }
}

async fn verify_round_found_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (round_a, round_b): (Uuid, Uuid),
) {
    use SpaceGoalRoundFound::*;
    for (number, (label, round_id)) in [
        ("cross-tenant round_id", round_b),
        ("own round_id", round_a),
    ]
    .into_iter()
    .enumerate()
    {
        let statement = Query::insert()
            .into_table(Table)
            .columns([RoundId, Position, TenantId, Words])
            .values_panic([
                round_id.into(),
                i32::try_from(number).unwrap().into(),
                refs.tenant_a.into(),
                "Observed log line".into(),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if round_id == round_a {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_round_found {label} insert"));
        }
    }
}

async fn verify_finding_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (round_a, round_b): (Uuid, Uuid),
) {
    let own = (refs.goal_a, refs.check_a, refs.person_a, Some(round_a));
    for (number, (label, row)) in [
        ("cross-tenant goal_id", (refs.goal_b, own.1, own.2, None)),
        ("cross-tenant check_id", (own.0, refs.check_b, own.2, None)),
        (
            "cross-tenant person_id",
            (own.0, own.1, refs.person_b, None),
        ),
        (
            "cross-tenant round_id",
            (own.0, own.1, own.2, Some(round_b)),
        ),
        ("own goal, check, person and round", own),
    ]
    .into_iter()
    .enumerate()
    {
        let statement = finding_insert_statement(refs, number + 1, row);
        let result = fixture.database.execute(&statement).await;
        if row == own {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_finding {label} insert"));
        }
    }
}

fn finding_insert_statement(
    refs: &TaskFileRefs,
    number: usize,
    (goal_id, check_id, person, round_id): (Uuid, Uuid, Uuid, Option<Uuid>),
) -> InsertStatement {
    use SpaceGoalFinding::*;
    Query::insert()
        .into_table(Table)
        .columns([
            Id,
            TenantId,
            GoalId,
            CheckId,
            Number,
            WordingVersion,
            PersonId,
            Independent,
            SetsState,
            Verdict,
            State,
            Failures,
            RoundId,
            CreatedAt,
        ])
        .values_panic([
            Uuid::now_v7().into(),
            refs.tenant_a.into(),
            goal_id.into(),
            check_id.into(),
            i64::try_from(number).unwrap().into(),
            1.into(),
            person.into(),
            true.into(),
            true.into(),
            "passed".into(),
            "passed".into(),
            0.into(),
            round_id.into(),
            refs.now.into(),
        ])
        .to_owned()
}

async fn verify_verifier_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    use SpaceGoalVerifier::*;
    let own = (refs.goal_a, refs.person_a);
    for (label, (goal_id, sponsor)) in [
        ("cross-tenant goal_id", (refs.goal_b, own.1)),
        ("same-tenant cross-space goal_id", (refs.goal_a2, own.1)),
        ("cross-tenant sponsor_person_id", (own.0, refs.person_b)),
        ("own goal and sponsor", own),
    ] {
        let statement = Query::insert()
            .into_table(Table)
            .columns([
                GoalId,
                AgentId,
                TenantId,
                SpaceId,
                SponsorPersonId,
                CreatedAt,
            ])
            .values_panic([
                goal_id.into(),
                refs.agent_a.into(),
                refs.tenant_a.into(),
                refs.space_a.into(),
                sponsor.into(),
                refs.now.into(),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if (goal_id, sponsor) == own {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_verifier {label} insert"));
        }
    }
}

async fn verify_goal_plan_tables(fixture: &Fixture, refs: &TaskFileRefs) {
    let (plan_a, plan_b) = verify_goal_plan_inserts(fixture, refs).await;
    verify_plan_milestone_inserts(fixture, refs, (plan_a, plan_b)).await;
    verify_plan_milestone_check_inserts(fixture, refs, (plan_a, plan_b)).await;
    verify_plan_item_inserts(fixture, refs, (plan_a, plan_b)).await;
    verify_plan_item_check_inserts(fixture, refs, (plan_a, plan_b)).await;
    verify_plan_drop_inserts(fixture, refs, (plan_a, plan_b)).await;
}

async fn verify_goal_plan_inserts(fixture: &Fixture, refs: &TaskFileRefs) -> (Uuid, Uuid) {
    let mut plan_a = Uuid::nil();
    let own = (refs.goal_a, refs.agent_a, refs.person_a);
    for (number, (label, row)) in [
        ("cross-tenant goal_id", (refs.goal_b, own.1, own.2)),
        (
            "same-tenant cross-space goal_id",
            (refs.goal_a2, own.1, own.2),
        ),
        ("cross-tenant person_id", (own.0, own.1, refs.person_b)),
        ("own goal, agent and person", own),
    ]
    .into_iter()
    .enumerate()
    {
        let (id, statement) = plan_insert_statement(
            (refs.tenant_a, refs.space_a),
            row,
            i64::try_from(number + 1).unwrap(),
            refs.now,
        );
        let result = fixture.database.execute(&statement).await;
        if row == own {
            result.unwrap();
            plan_a = id;
        } else {
            assert_fk_error(result, &format!("space_goal_plan {label} insert"));
        }
    }
    let (plan_b, stmt_b) = plan_insert_statement(
        (refs.tenant_b, refs.space_b),
        (refs.goal_b, refs.agent_b, refs.person_b),
        1,
        refs.now,
    );
    fixture.database.execute(&stmt_b).await.unwrap();
    (plan_a, plan_b)
}

fn plan_insert_statement(
    (tenant_id, space_id): (Uuid, Uuid),
    (goal_id, agent_id, person_id): (Uuid, Uuid, Uuid),
    number: i64,
    now: DateTime<FixedOffset>,
) -> (Uuid, InsertStatement) {
    use SpaceGoalPlan::*;
    let id = Uuid::now_v7();
    let statement = Query::insert()
        .into_table(Table)
        .columns([
            Id, TenantId, SpaceId, GoalId, Number, Base, Reason, RoundCap, AgentId, PersonId,
            CreatedAt,
        ])
        .values_panic([
            id.into(),
            tenant_id.into(),
            space_id.into(),
            goal_id.into(),
            number.into(),
            0_i64.into(),
            "FK plan".into(),
            Option::<i64>::None.into(),
            agent_id.into(),
            person_id.into(),
            now.into(),
        ])
        .to_owned();
    (id, statement)
}

async fn verify_plan_milestone_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (plan_a, plan_b): (Uuid, Uuid),
) {
    use SpaceGoalPlanMilestone::*;
    for (label, plan_id) in [("cross-tenant plan_id", plan_b), ("own plan_id", plan_a)] {
        let statement = Query::insert()
            .into_table(Table)
            .columns([PlanId, Number, TenantId, Position, Name])
            .values_panic([
                plan_id.into(),
                1_i64.into(),
                refs.tenant_a.into(),
                0_i32.into(),
                "M1".into(),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if plan_id == plan_a {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_plan_milestone {label} insert"));
        }
    }
}

async fn verify_plan_milestone_check_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (plan_a, plan_b): (Uuid, Uuid),
) {
    use SpaceGoalPlanMilestoneCheck::*;
    let own = (plan_a, refs.check_a);
    for (label, row) in [
        ("cross-tenant plan_id", (plan_b, own.1)),
        ("cross-tenant check_id", (own.0, refs.check_b)),
        ("own milestone check", own),
    ] {
        let statement = Query::insert()
            .into_table(Table)
            .columns([PlanId, Number, CheckId, TenantId])
            .values_panic([
                row.0.into(),
                1_i64.into(),
                row.1.into(),
                refs.tenant_a.into(),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if row == own {
            result.unwrap();
        } else {
            assert_fk_error(
                result,
                &format!("space_goal_plan_milestone_check {label} insert"),
            );
        }
    }
}

async fn verify_plan_item_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (plan_a, plan_b): (Uuid, Uuid),
) {
    use SpaceGoalPlanItem::*;
    let task_a = task_id_expr(refs.space_a, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    for (label, plan_id, task_id, for_person, ok) in [
        (
            "cross-tenant plan_id",
            plan_b,
            task_a.clone(),
            refs.person_a,
            false,
        ),
        ("cross-tenant task_id", plan_a, task_b, refs.person_a, false),
        (
            "cross-tenant for_person_id",
            plan_a,
            task_a.clone(),
            refs.person_b,
            false,
        ),
        ("own plan item", plan_a, task_a, refs.person_a, true),
    ] {
        let statement = Query::insert()
            .into_table(Table)
            .columns([
                PlanId,
                TaskId,
                TenantId,
                Position,
                MilestoneNumber,
                ForPersonId,
                FollowsUpId,
                Brief,
                Created,
            ])
            .values_panic([
                Expr::val(plan_id),
                task_id,
                Expr::val(refs.tenant_a),
                Expr::val(0_i32),
                Expr::val(Some(1_i64)),
                Expr::val(for_person),
                Expr::val(Option::<Uuid>::None),
                Expr::val(Option::<String>::None),
                Expr::val(true),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if ok {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_plan_item {label} insert"));
        }
    }
}

async fn verify_plan_item_check_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (plan_a, plan_b): (Uuid, Uuid),
) {
    use SpaceGoalPlanItemCheck::*;
    let task_a = task_id_expr(refs.space_a, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    for (label, plan_id, task_id, check_id, ok) in [
        (
            "cross-tenant plan_id",
            plan_b,
            task_a.clone(),
            refs.check_a,
            false,
        ),
        ("cross-tenant task_id", plan_a, task_b, refs.check_a, false),
        (
            "cross-tenant check_id",
            plan_a,
            task_a.clone(),
            refs.check_b,
            false,
        ),
        ("own plan item check", plan_a, task_a, refs.check_a, true),
    ] {
        let statement = Query::insert()
            .into_table(Table)
            .columns([PlanId, TaskId, CheckId, TenantId, Verifies])
            .values_panic([
                Expr::val(plan_id),
                task_id,
                Expr::val(check_id),
                Expr::val(refs.tenant_a),
                Expr::val(false),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if ok {
            result.unwrap();
        } else {
            assert_fk_error(
                result,
                &format!("space_goal_plan_item_check {label} insert"),
            );
        }
    }
}

async fn verify_plan_drop_inserts(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (plan_a, plan_b): (Uuid, Uuid),
) {
    use SpaceGoalPlanDrop::*;
    let task_a = task_id_expr(refs.space_a, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    for (label, plan_id, task_id, ok) in [
        ("cross-tenant plan_id", plan_b, task_a.clone(), false),
        ("cross-tenant task_id", plan_a, task_b, false),
        ("own plan drop", plan_a, task_a, true),
    ] {
        let statement = Query::insert()
            .into_table(Table)
            .columns([PlanId, TaskId, TenantId, Outcome])
            .values_panic([
                Expr::val(plan_id),
                task_id,
                Expr::val(refs.tenant_a),
                Expr::val("canceled"),
            ])
            .to_owned();
        let result = fixture.database.execute(&statement).await;
        if ok {
            result.unwrap();
        } else {
            assert_fk_error(result, &format!("space_goal_plan_drop {label} insert"));
        }
    }
}

fn pursuit_insert_statement(
    (tenant_id, space_id): (Uuid, Uuid),
    (goal_id, agent_id, sponsor): (Uuid, Uuid, Uuid),
    now: DateTime<FixedOffset>,
) -> (Uuid, InsertStatement) {
    use SpaceGoalPursuit::*;
    let id = Uuid::now_v7();
    let statement = Query::insert()
        .into_table(Table)
        .columns([
            Id,
            TenantId,
            SpaceId,
            GoalId,
            AgentId,
            SponsorPersonId,
            StartedAt,
            CreatedAt,
            UpdatedAt,
        ])
        .values_panic([
            id.into(),
            tenant_id.into(),
            space_id.into(),
            goal_id.into(),
            agent_id.into(),
            sponsor.into(),
            now.into(),
            now.into(),
            now.into(),
        ])
        .to_owned();
    (id, statement)
}

async fn verify_pursuit_inserts(fixture: &Fixture, refs: &TaskFileRefs) -> (Uuid, Uuid) {
    let own = (refs.goal_a, refs.person_a);
    let mut own_id = Uuid::nil();
    for (label, (goal_id, sponsor)) in [
        ("cross-tenant goal_id", (refs.goal_b, own.1)),
        ("same-tenant cross-space goal_id", (refs.goal_a2, own.1)),
        ("cross-tenant sponsor_person_id", (own.0, refs.person_b)),
        ("own goal and sponsor", own),
    ] {
        let (id, statement) = pursuit_insert_statement(
            (refs.tenant_a, refs.space_a),
            (goal_id, refs.agent_a, sponsor),
            refs.now,
        );
        let result = fixture.database.execute(&statement).await;
        if (goal_id, sponsor) == own {
            result.unwrap();
            own_id = id;
        } else {
            assert_fk_error(result, &format!("space_goal_pursuit {label} insert"));
        }
    }
    let (pursuit_b, statement_b) = pursuit_insert_statement(
        (refs.tenant_b, refs.space_b),
        (refs.goal_b, refs.agent_b, refs.person_b),
        refs.now,
    );
    fixture.database.execute(&statement_b).await.unwrap();
    (own_id, pursuit_b)
}

type TaskRowRefs = (
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<SimpleExpr>,
    Option<SimpleExpr>,
);

type TaskInsertCase = (&'static str, (Uuid, Uuid, Uuid), TaskRowRefs, i64);

fn task_insert_cases(refs: &TaskFileRefs) -> Vec<TaskInsertCase> {
    let task_b = task_id_expr(refs.space_b, 1);
    let task_a2 = task_id_expr(refs.space_a2, 1);
    let same_a = (refs.tenant_a, refs.space_a, refs.person_a);
    let mut cases = vec![
        (
            "space_task cross-tenant space_id insert",
            (refs.tenant_a, refs.space_b, refs.person_a),
            (None, None, None, None, None),
            101,
        ),
        (
            "space_task cross-tenant person_id insert",
            (refs.tenant_a, refs.space_a, refs.person_b),
            (None, None, None, None, None),
            102,
        ),
        (
            "space_task cross-tenant planner_person_id insert",
            same_a,
            (None, Some(refs.person_b), None, None, None),
            103,
        ),
        (
            "space_task cross-tenant state_changed_by insert",
            same_a,
            (None, None, Some(refs.person_b), None, None),
            104,
        ),
        (
            "space_task cross-tenant parent_id insert",
            same_a,
            (None, None, None, Some(task_b.clone()), None),
            105,
        ),
        (
            "space_task same-tenant cross-space parent_id insert",
            same_a,
            (None, None, None, Some(task_a2.clone()), None),
            106,
        ),
        (
            "space_task cross-tenant cancel_of insert",
            same_a,
            (None, None, None, None, Some(task_b)),
            107,
        ),
        (
            "space_task same-tenant cross-space cancel_of insert",
            same_a,
            (None, None, None, None, Some(task_a2)),
            109,
        ),
    ];
    cases.extend(task_goal_insert_cases(refs, same_a));
    cases
}

fn task_goal_insert_cases(refs: &TaskFileRefs, same_a: (Uuid, Uuid, Uuid)) -> [TaskInsertCase; 2] {
    [
        (
            "space_task cross-tenant goal_id insert",
            same_a,
            (Some(refs.goal_b), None, None, None, None),
            110,
        ),
        (
            "space_task same-tenant cross-space goal_id insert",
            same_a,
            (Some(refs.goal_a2), None, None, None, None),
            111,
        ),
    ]
}

async fn verify_task_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let task_a = task_id_expr(refs.space_a, 1);
    insert_task_row(
        fixture,
        refs,
        (refs.tenant_a, refs.space_a, refs.person_a),
        (Some(refs.goal_a), None, None, Some(task_a.clone()), None),
        100,
    )
    .await
    .unwrap();
    insert_task_row(
        fixture,
        refs,
        (refs.tenant_a, refs.space_a, refs.person_a),
        (None, None, None, None, Some(task_a)),
        108,
    )
    .await
    .unwrap();
    for (label, ids, refs_opt, number) in task_insert_cases(refs) {
        assert_fk_error(
            insert_task_row(fixture, refs, ids, refs_opt, number).await,
            label,
        );
    }
}

async fn verify_checkpoint_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let task_a = task_id_expr(refs.space_a, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    for (label, tenant_id, task_id) in [
        (
            "space_checkpoint cross-tenant task_id insert",
            refs.tenant_a,
            task_b,
        ),
        (
            "space_checkpoint wrong tenant_id insert",
            refs.tenant_b,
            task_a,
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceCheckpoint::Table)
                .columns([
                    SpaceCheckpoint::Id,
                    SpaceCheckpoint::TenantId,
                    SpaceCheckpoint::TaskId,
                    SpaceCheckpoint::AgentId,
                    SpaceCheckpoint::Headline,
                    SpaceCheckpoint::Chapter,
                    SpaceCheckpoint::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    tenant_id.into(),
                    task_id,
                    refs.agent_a.into(),
                    "Cross".into(),
                    99_i64.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_task_result_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let task_a = task_id_expr(refs.space_a, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    let columns = [
        SpaceTaskResult::Id,
        SpaceTaskResult::TenantId,
        SpaceTaskResult::TaskId,
        SpaceTaskResult::Version,
        SpaceTaskResult::Headline,
        SpaceTaskResult::PersonId,
        SpaceTaskResult::AgentId,
        SpaceTaskResult::NoReviewerYet,
        SpaceTaskResult::CheckpointId,
        SpaceTaskResult::CreatedAt,
        SpaceTaskResult::UpdatedAt,
    ];
    for (label, task_id, version, person_id, checkpoint_id) in [
        (
            "space_task_result cross-tenant task_id insert",
            task_b,
            99_i64,
            refs.person_a,
            None,
        ),
        (
            "space_task_result cross-tenant person_id insert",
            task_a.clone(),
            99_i64,
            refs.person_b,
            None,
        ),
        (
            "space_task_result cross-tenant checkpoint_id insert",
            task_a,
            0_i64,
            refs.person_a,
            Some(refs.cp_b),
        ),
    ] {
        let mut insert = Query::insert();
        insert
            .into_table(SpaceTaskResult::Table)
            .columns(columns)
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                task_id,
                version.into(),
                "Cross".into(),
                person_id.into(),
                refs.agent_a.into(),
                false.into(),
                checkpoint_id.into(),
                refs.now.into(),
                refs.now.into(),
            ]);
        exec_fk_error(fixture, &insert, label).await;
    }
}

async fn verify_verified_item_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let res_b = result_id_expr(refs.space_b, 1, 1);
    for (label, result_id, checkpoint_id) in [
        (
            "space_task_verified_item cross-tenant task_result_id insert",
            res_b,
            None,
        ),
        (
            "space_task_verified_item cross-tenant checkpoint_id insert",
            res_a,
            Some(refs.cp_b),
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceTaskVerifiedItem::Table)
                .columns([
                    SpaceTaskVerifiedItem::Id,
                    SpaceTaskVerifiedItem::TenantId,
                    SpaceTaskVerifiedItem::TaskResultId,
                    SpaceTaskVerifiedItem::Number,
                    SpaceTaskVerifiedItem::What,
                    SpaceTaskVerifiedItem::AgentOutcome,
                    SpaceTaskVerifiedItem::CheckpointId,
                    SpaceTaskVerifiedItem::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    result_id,
                    99_i64.into(),
                    "Cross check".into(),
                    "pass".into(),
                    checkpoint_id.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_verified_outcome_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    for (label, item_id, person_id) in [
        (
            "space_task_verified_outcome cross-tenant verified_item_id insert",
            refs.item_b,
            refs.person_a,
        ),
        (
            "space_task_verified_outcome cross-tenant person_id insert",
            refs.item_a,
            refs.person_b,
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceTaskVerifiedOutcome::Table)
                .columns([
                    SpaceTaskVerifiedOutcome::Id,
                    SpaceTaskVerifiedOutcome::TenantId,
                    SpaceTaskVerifiedOutcome::VerifiedItemId,
                    SpaceTaskVerifiedOutcome::Sequence,
                    SpaceTaskVerifiedOutcome::Pass,
                    SpaceTaskVerifiedOutcome::Independent,
                    SpaceTaskVerifiedOutcome::PersonId,
                    SpaceTaskVerifiedOutcome::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    item_id.into(),
                    99_i64.into(),
                    true.into(),
                    true.into(),
                    person_id.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_decision_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let res_b = result_id_expr(refs.space_b, 1, 1);
    for (label, result_id, checkpoint_id) in [
        (
            "space_task_result_decision cross-tenant task_result_id insert",
            res_b,
            None,
        ),
        (
            "space_task_result_decision cross-tenant checkpoint_id insert",
            res_a,
            Some(refs.cp_b),
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceTaskResultDecision::Table)
                .columns([
                    SpaceTaskResultDecision::Id,
                    SpaceTaskResultDecision::TenantId,
                    SpaceTaskResultDecision::TaskResultId,
                    SpaceTaskResultDecision::Number,
                    SpaceTaskResultDecision::Choice,
                    SpaceTaskResultDecision::CheckpointId,
                    SpaceTaskResultDecision::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    result_id,
                    99_i64.into(),
                    "Cross choice".into(),
                    checkpoint_id.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_open_note_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let res_b = result_id_expr(refs.space_b, 1, 1);
    for (label, result_id, checkpoint_id) in [
        (
            "space_task_result_open_note cross-tenant task_result_id insert",
            res_b,
            None,
        ),
        (
            "space_task_result_open_note cross-tenant checkpoint_id insert",
            res_a,
            Some(refs.cp_b),
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceTaskResultOpenNote::Table)
                .columns([
                    SpaceTaskResultOpenNote::Id,
                    SpaceTaskResultOpenNote::TenantId,
                    SpaceTaskResultOpenNote::TaskResultId,
                    SpaceTaskResultOpenNote::Number,
                    SpaceTaskResultOpenNote::Kind,
                    SpaceTaskResultOpenNote::Text,
                    SpaceTaskResultOpenNote::CheckpointId,
                    SpaceTaskResultOpenNote::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    result_id,
                    99_i64.into(),
                    "note".into(),
                    "Cross note".into(),
                    checkpoint_id.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

type FileInsertCase = (&'static str, Uuid, SimpleExpr, Uuid, i64, &'static str);

fn agent_file_insert_cases(refs: &TaskFileRefs) -> [FileInsertCase; 5] {
    let task_a = task_id_expr(refs.space_a, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    let task_a2 = task_id_expr(refs.space_a2, 1);
    [
        (
            "space_agent_file cross-tenant space_id insert",
            refs.space_b,
            task_a.clone(),
            refs.person_a,
            101,
            "https://example.com/cross-space",
        ),
        (
            "space_agent_file cross-tenant task_id insert",
            refs.space_a,
            task_b.clone(),
            refs.person_a,
            102,
            "https://example.com/cross-task",
        ),
        (
            "space_agent_file cross-tenant (space_id, task_id) insert",
            refs.space_b,
            task_b,
            refs.person_a,
            103,
            "https://example.com/cross-both",
        ),
        (
            "space_agent_file same-tenant cross-space task_id insert",
            refs.space_a,
            task_a2,
            refs.person_a,
            104,
            "https://example.com/same-tenant-cross-space",
        ),
        (
            "space_agent_file cross-tenant recorded_for_person_id insert",
            refs.space_a,
            task_a,
            refs.person_b,
            105,
            "https://example.com/cross-person",
        ),
    ]
}

async fn verify_agent_file_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let task_a = task_id_expr(refs.space_a, 1);
    insert_link_file_row(
        fixture,
        refs,
        (refs.tenant_a, refs.space_a, task_a, refs.person_a),
        100,
        "https://example.com/ok",
    )
    .await
    .unwrap();
    for (label, space_id, task_id, person_id, number, addr) in agent_file_insert_cases(refs) {
        assert_fk_error(
            insert_link_file_row(
                fixture,
                refs,
                (refs.tenant_a, space_id, task_id, person_id),
                number,
                addr,
            )
            .await,
            label,
        );
    }
}

async fn verify_deliverable_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let res_b = result_id_expr(refs.space_b, 1, 1);
    for (label, result_id, file_id) in [
        (
            "space_task_result_deliverable cross-tenant task_result_id insert",
            res_b,
            refs.file_a,
        ),
        (
            "space_task_result_deliverable cross-tenant file_id insert",
            res_a,
            refs.file_b,
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceTaskResultDeliverable::Table)
                .columns([
                    SpaceTaskResultDeliverable::Id,
                    SpaceTaskResultDeliverable::TenantId,
                    SpaceTaskResultDeliverable::TaskResultId,
                    SpaceTaskResultDeliverable::Position,
                    SpaceTaskResultDeliverable::FileId,
                    SpaceTaskResultDeliverable::FileNumber,
                    SpaceTaskResultDeliverable::Role,
                    SpaceTaskResultDeliverable::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    result_id,
                    99_i64.into(),
                    file_id.into(),
                    99_i64.into(),
                    "requested".into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

fn next_link_token(prefix: char) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let value = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}{value:07x}")
}

async fn insert_task_row(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    (goal_id, planner_person_id, state_changed_by, parent_id, cancel_of): TaskRowRefs,
    number: i64,
) -> Result<sea_orm::ExecResult, DbErr> {
    const COLUMNS: [SpaceTask; 29] = [
        SpaceTask::Id,
        SpaceTask::TenantId,
        SpaceTask::SpaceId,
        SpaceTask::Number,
        SpaceTask::RandomId,
        SpaceTask::LinkToken,
        SpaceTask::PersonId,
        SpaceTask::AgentId,
        SpaceTask::Holder,
        SpaceTask::LastHolderWriteAt,
        SpaceTask::Quiet,
        SpaceTask::GoalId,
        SpaceTask::ParentId,
        SpaceTask::PlannerPersonId,
        SpaceTask::StateChangedBy,
        SpaceTask::StateChangedAt,
        SpaceTask::StateReason,
        SpaceTask::CreatedAt,
        SpaceTask::Title,
        SpaceTask::State,
        SpaceTask::ResultVersion,
        SpaceTask::ResultRevision,
        SpaceTask::StartedAt,
        SpaceTask::EndedAt,
        SpaceTask::LastActivityAt,
        SpaceTask::CheckpointCount,
        SpaceTask::CancelCode,
        SpaceTask::CancelWords,
        SpaceTask::CancelOf,
    ];
    let values = task_row_values(
        refs,
        (tenant_id, space_id, person_id),
        (
            goal_id,
            planner_person_id,
            state_changed_by,
            parent_id,
            cancel_of,
        ),
        number,
    );
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(SpaceTask::Table)
                .columns(COLUMNS)
                .values_panic(values),
        )
        .await
}

fn task_row_values(
    refs: &TaskFileRefs,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    (goal_id, planner_person_id, state_changed_by, parent_id, cancel_of): TaskRowRefs,
    number: i64,
) -> [SimpleExpr; 29] {
    let is_cancel = cancel_of.is_some();
    [
        Uuid::now_v7().into(),
        tenant_id.into(),
        space_id.into(),
        number.into(),
        Uuid::now_v7().into(),
        next_link_token('t').into(),
        person_id.into(),
        refs.agent_a.into(),
        (!is_cancel).then_some(refs.agent_a).into(),
        refs.now.into(),
        false.into(),
        goal_id.into(),
        parent_id.unwrap_or_else(|| Option::<Uuid>::None.into()),
        planner_person_id.into(),
        state_changed_by.into(),
        refs.now.into(),
        is_cancel.then_some("duplicate").into(),
        refs.now.into(),
        "FK probe".into(),
        if is_cancel { "canceled" } else { "working" }.into(),
        0_i64.into(),
        0_i64.into(),
        refs.now.into(),
        is_cancel.then_some(refs.now).into(),
        refs.now.into(),
        0_i64.into(),
        is_cancel.then_some("duplicate").into(),
        is_cancel.then_some("dup").into(),
        cancel_of.unwrap_or_else(|| Option::<Uuid>::None.into()),
    ]
}

async fn verify_verdict_foreign_keys_and_delete(fixture: &Fixture, refs: &TaskFileRefs) {
    let dup_target = new_task(&fixture.state, &fixture.agent, "Verdict Dup Target A").await;
    let verdict_task = new_task(&fixture.state, &fixture.agent, "Verdict A").await;
    finish_seeded_task(fixture, &fixture.agent, &verdict_task).await;
    fixture
        .state
        .run_write(async |write| {
            decline_task(
                write,
                &fixture.person,
                TaskTarget {
                    path_space: Some(SPACE),
                    task_id: &verdict_task.key,
                },
                DeclineTaskInput::builder()
                    .version(1)
                    .reason(TaskDeclineReason::Duplicate)
                    .of(Some(dup_target.key.clone()))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let verdict_num = task_number(&verdict_task);
    let dup_num = task_number(&dup_target);
    verify_verdict_updates(fixture, refs, verdict_num).await;
    verify_verdict_no_action_deletes(fixture, refs, verdict_num, dup_num).await;
    verify_verdict_inserts(fixture, refs, dup_num).await;
    verify_delete_task_with_verdicts(fixture, &dup_target, &verdict_task).await;
}

fn task_number(task: &CreatedTask) -> i64 {
    task.key.strip_prefix("T-").unwrap().parse().unwrap()
}

type VerdictUpdateCase = (
    &'static str,
    SpaceTaskVerdict,
    SimpleExpr,
    Option<(SpaceTaskVerdict, SimpleExpr)>,
);

fn verdict_update_cases(refs: &TaskFileRefs) -> [VerdictUpdateCase; 6] {
    [
        (
            "space_task_verdict cross-tenant space_id update",
            SpaceTaskVerdict::SpaceId,
            refs.space_b.into(),
            None,
        ),
        (
            "space_task_verdict cross-tenant task_result_id update",
            SpaceTaskVerdict::TaskResultId,
            result_id_expr(refs.space_b, 1, 1),
            Some((SpaceTaskVerdict::Sequence, 99_i64.into())),
        ),
        (
            "space_task_verdict cross-tenant decided_by update",
            SpaceTaskVerdict::DecidedBy,
            refs.person_b.into(),
            None,
        ),
        (
            "space_task_verdict cross-tenant decline_of_task_id update",
            SpaceTaskVerdict::DeclineOfTaskId,
            task_id_expr(refs.space_b, 1),
            None,
        ),
        (
            "space_task_verdict same-tenant cross-space decline_of_task_id update",
            SpaceTaskVerdict::DeclineOfTaskId,
            task_id_expr(refs.space_a2, 1),
            None,
        ),
        (
            "space_task_verdict cross-tenant tenant_id update",
            SpaceTaskVerdict::TenantId,
            refs.tenant_b.into(),
            None,
        ),
    ]
}

async fn verify_verdict_updates(fixture: &Fixture, refs: &TaskFileRefs, verdict_num: i64) {
    let res_verdict = result_id_expr(refs.space_a, verdict_num, 1);
    for (label, col, val, extra) in verdict_update_cases(refs) {
        let mut update = Query::update();
        update
            .table(SpaceTaskVerdict::Table)
            .value(col, val)
            .and_where(Expr::col(SpaceTaskVerdict::TaskResultId).eq(res_verdict.clone()));
        if let Some((extra_col, extra_val)) = extra {
            update.value(extra_col, extra_val);
        }
        exec_fk_error(fixture, &update, label).await;
    }
}

async fn verify_verdict_no_action_deletes(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    verdict_num: i64,
    dup_num: i64,
) {
    exec_fk_error(
        fixture,
        Query::delete()
            .from_table(SpaceTaskResult::Table)
            .and_where(
                Expr::col(SpaceTaskResult::TaskId).eq(task_id_expr(refs.space_a, verdict_num)),
            ),
        "raw DELETE FROM space_task_result with space_task_verdict refused by ON DELETE NO ACTION",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::delete()
            .from_table(SpaceTask::Table)
            .and_where(Expr::col(SpaceTask::SpaceId).eq(refs.space_a))
            .and_where(Expr::col(SpaceTask::Number).eq(dup_num)),
        "raw DELETE FROM space_task with decline_of_task_id refused by ON DELETE NO ACTION",
    )
    .await;
}

type VerdictInsertCase = (
    &'static str,
    (Uuid, Uuid, SimpleExpr, Uuid),
    Option<SimpleExpr>,
    i64,
);

fn verdict_insert_cases(refs: &TaskFileRefs) -> [VerdictInsertCase; 6] {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let res_b = result_id_expr(refs.space_b, 1, 1);
    let task_b = task_id_expr(refs.space_b, 1);
    let task_a2 = task_id_expr(refs.space_a2, 1);
    [
        (
            "space_task_verdict cross-tenant space_id insert",
            (refs.tenant_a, refs.space_b, res_a.clone(), refs.person_a),
            None,
            101,
        ),
        (
            "space_task_verdict cross-tenant task_result_id insert",
            (refs.tenant_a, refs.space_a, res_b, refs.person_a),
            None,
            102,
        ),
        (
            "space_task_verdict wrong tenant_id for task_result_id insert",
            (refs.tenant_b, refs.space_b, res_a.clone(), refs.person_b),
            None,
            103,
        ),
        (
            "space_task_verdict cross-tenant decided_by insert",
            (refs.tenant_a, refs.space_a, res_a.clone(), refs.person_b),
            None,
            104,
        ),
        (
            "space_task_verdict cross-tenant decline_of_task_id insert",
            (refs.tenant_a, refs.space_a, res_a.clone(), refs.person_a),
            Some(task_b),
            105,
        ),
        (
            "space_task_verdict same-tenant cross-space decline_of_task_id insert",
            (refs.tenant_a, refs.space_a, res_a, refs.person_a),
            Some(task_a2),
            106,
        ),
    ]
}

async fn verify_verdict_inserts(fixture: &Fixture, refs: &TaskFileRefs, dup_num: i64) {
    let res_a = result_id_expr(refs.space_a, 1, 1);
    let dup_expr = task_id_expr(refs.space_a, dup_num);
    insert_verdict_row(
        fixture,
        refs,
        (refs.tenant_a, refs.space_a, res_a, refs.person_a),
        Some(dup_expr),
        100,
    )
    .await
    .unwrap();
    for (label, ids, decline_of, seq) in verdict_insert_cases(refs) {
        assert_fk_error(
            insert_verdict_row(fixture, refs, ids, decline_of, seq).await,
            label,
        );
    }
}

async fn insert_verdict_row(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (tenant_id, space_id, task_result_id, decided_by): (Uuid, Uuid, SimpleExpr, Uuid),
    decline_of_task_id: Option<SimpleExpr>,
    sequence: i64,
) -> Result<sea_orm::ExecResult, DbErr> {
    let is_dup = decline_of_task_id.is_some();
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(SpaceTaskVerdict::Table)
                .columns([
                    SpaceTaskVerdict::Id,
                    SpaceTaskVerdict::TenantId,
                    SpaceTaskVerdict::SpaceId,
                    SpaceTaskVerdict::TaskResultId,
                    SpaceTaskVerdict::Sequence,
                    SpaceTaskVerdict::Verdict,
                    SpaceTaskVerdict::DecidedBy,
                    SpaceTaskVerdict::DecidedChannel,
                    SpaceTaskVerdict::OwnParty,
                    SpaceTaskVerdict::DeclineReason,
                    SpaceTaskVerdict::DeclineOfTaskId,
                    SpaceTaskVerdict::CreatedAt,
                    SpaceTaskVerdict::UpdatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    tenant_id.into(),
                    space_id.into(),
                    task_result_id,
                    sequence.into(),
                    if is_dup { "declined" } else { "accepted" }.into(),
                    decided_by.into(),
                    "web".into(),
                    false.into(),
                    is_dup.then_some("duplicate").into(),
                    decline_of_task_id.unwrap_or_else(|| Option::<Uuid>::None.into()),
                    refs.now.into(),
                    refs.now.into(),
                ]),
        )
        .await
}

async fn verify_delete_task_with_verdicts(
    fixture: &Fixture,
    dup_target: &CreatedTask,
    verdict_task: &CreatedTask,
) {
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(dup_target)).await)
        .await
        .unwrap();
    let dup_err = read_task(
        &fixture.state,
        &fixture.person,
        SPACE,
        &dup_target.key,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(dup_err.code(), "task.not_found");
    let read = read_task(
        &fixture.state,
        &fixture.person,
        SPACE,
        &verdict_task.key,
        None,
    )
    .await
    .unwrap();
    assert_eq!(read.task.verdicts.len(), 1);
    assert!(read.task.verdicts[0].decline_of.is_none());
    fixture
        .state
        .run_write(async |write| delete_task(write, &fixture.person, target(verdict_task)).await)
        .await
        .unwrap();
    let verdict_err = read_task(
        &fixture.state,
        &fixture.person,
        SPACE,
        &verdict_task.key,
        None,
    )
    .await
    .unwrap_err();
    assert_eq!(verdict_err.code(), "task.not_found");
}

async fn exec_fk_error<S: StatementBuilder>(fixture: &Fixture, statement: &S, label: &str) {
    assert_fk_error(fixture.database.execute(statement).await, label);
}

async fn insert_link_file_row(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (tenant_id, space_id, task_id, recorded_for_person_id): (Uuid, Uuid, SimpleExpr, Uuid),
    number: i64,
    address: &str,
) -> Result<sea_orm::ExecResult, DbErr> {
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(SpaceAgentFile::Table)
                .columns([
                    SpaceAgentFile::Id,
                    SpaceAgentFile::TenantId,
                    SpaceAgentFile::SpaceId,
                    SpaceAgentFile::TaskId,
                    SpaceAgentFile::AgentId,
                    SpaceAgentFile::RecordedForPersonId,
                    SpaceAgentFile::Number,
                    SpaceAgentFile::LinkToken,
                    SpaceAgentFile::Summary,
                    SpaceAgentFile::CreatedAt,
                    SpaceAgentFile::CompletedAt,
                    SpaceAgentFile::LinkAddress,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    tenant_id.into(),
                    space_id.into(),
                    task_id,
                    refs.agent_a.into(),
                    recorded_for_person_id.into(),
                    number.into(),
                    next_link_token('f').into(),
                    "Link".into(),
                    refs.now.into(),
                    refs.now.into(),
                    address.into(),
                ]),
        )
        .await
}

fn task_id_expr(space_id: Uuid, number: i64) -> SimpleExpr {
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(SpaceTask::Id)
                .from(SpaceTask::Table)
                .and_where(Expr::col(SpaceTask::SpaceId).eq(space_id))
                .and_where(Expr::col(SpaceTask::Number).eq(number))
                .to_owned()
                .into(),
        ),
    )
}

fn result_id_expr(space_id: Uuid, task_number: i64, version: i64) -> SimpleExpr {
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(SpaceTaskResult::Id)
                .from(SpaceTaskResult::Table)
                .and_where(
                    Expr::col(SpaceTaskResult::TaskId).eq(task_id_expr(space_id, task_number)),
                )
                .and_where(Expr::col(SpaceTaskResult::Version).eq(version))
                .to_owned()
                .into(),
        ),
    )
}

async fn verify_composite_foreign_keys(fixture: &Fixture) {
    fixture.space().await;
    let other = other_tenant(fixture).await;
    let space_a = read_space(&fixture.state, &fixture.person, SPACE)
        .await
        .unwrap()
        .id;
    let space_b = read_space(&fixture.state, &other, SPACE).await.unwrap().id;
    let ctx = Tenants {
        now: Utc::now().fixed_offset(),
        space_a: space_a.parse().unwrap(),
        space_b: space_b.parse().unwrap(),
        tenant_a: fixture.person.tenant_id.parse().unwrap(),
        tenant_b: other.tenant_id.parse().unwrap(),
    };

    verify_space_tenant_fk(fixture, &ctx).await;
    verify_space_slug(fixture, &ctx).await;
    verify_agent_departure_notice(fixture, &ctx).await;
}

async fn verify_space_tenant_fk(fixture: &Fixture, ctx: &Tenants) {
    let missing = Uuid::now_v7();
    let result = fixture
        .database
        .execute(
            Query::insert()
                .into_table(Space::Table)
                .columns([
                    Space::Id,
                    Space::TenantId,
                    Space::Name,
                    Space::About,
                    Space::LinkToken,
                    Space::JoinCode,
                    Space::AgentOk,
                    Space::AgentRole,
                    Space::NextTaskNumber,
                    Space::NextKnowledgeNumber,
                    Space::NextAgentFileNumber,
                    Space::NextPersonRequestNumber,
                    Space::CreatedAt,
                    Space::UpdatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    missing.into(),
                    "Orphan".into(),
                    Option::<String>::None.into(),
                    "zzzzzzzz".into(),
                    "join-code".into(),
                    true.into(),
                    "contributor".into(),
                    1_i64.into(),
                    1_i64.into(),
                    1_i64.into(),
                    1_i64.into(),
                    ctx.now.into(),
                    ctx.now.into(),
                ]),
        )
        .await;
    assert_fk_error(result, "space nonexistent tenant insert");
}

async fn verify_space_slug(fixture: &Fixture, ctx: &Tenants) {
    assert_fk_error(
        insert_space_slug(fixture, ctx.tenant_a, "cross-slug", ctx.space_b, ctx.now).await,
        "space_slug cross-tenant space_id insert",
    );
    insert_space_slug(fixture, ctx.tenant_a, "valid-slug", ctx.space_a, ctx.now)
        .await
        .unwrap();
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(SpaceSlug::Table)
                    .value(SpaceSlug::SpaceId, ctx.space_b)
                    .and_where(Expr::col(SpaceSlug::TenantId).eq(ctx.tenant_a))
                    .and_where(Expr::col(SpaceSlug::Slug).eq("valid-slug")),
            )
            .await,
        "space_slug cross-tenant space_id update",
    );
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(SpaceSlug::Table)
                    .value(SpaceSlug::TenantId, ctx.tenant_b)
                    .and_where(Expr::col(SpaceSlug::TenantId).eq(ctx.tenant_a))
                    .and_where(Expr::col(SpaceSlug::Slug).eq("valid-slug")),
            )
            .await,
        "space_slug cross-tenant tenant_id update",
    );
}

async fn verify_agent_departure_notice(fixture: &Fixture, ctx: &Tenants) {
    let cross_agent = Uuid::now_v7();
    assert_fk_error(
        insert_departure_notice(fixture, cross_agent, ctx.tenant_a, ctx.space_b, ctx.now).await,
        "agent_departure_notice cross-tenant space_id insert",
    );
    let valid_agent = Uuid::now_v7();
    insert_departure_notice(fixture, valid_agent, ctx.tenant_a, ctx.space_a, ctx.now)
        .await
        .unwrap();
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(AgentDepartureNotice::Table)
                    .value(AgentDepartureNotice::SpaceId, ctx.space_b)
                    .and_where(Expr::col(AgentDepartureNotice::AgentId).eq(valid_agent)),
            )
            .await,
        "agent_departure_notice cross-tenant space_id update",
    );
    assert_fk_error(
        fixture
            .database
            .execute(
                Query::update()
                    .table(AgentDepartureNotice::Table)
                    .value(AgentDepartureNotice::TenantId, ctx.tenant_b)
                    .and_where(Expr::col(AgentDepartureNotice::AgentId).eq(valid_agent)),
            )
            .await,
        "agent_departure_notice cross-tenant tenant_id update",
    );
}

async fn insert_space_slug(
    fixture: &Fixture,
    tenant_id: Uuid,
    slug: &str,
    space_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<sea_orm::ExecResult, DbErr> {
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(SpaceSlug::Table)
                .columns([
                    SpaceSlug::TenantId,
                    SpaceSlug::Slug,
                    SpaceSlug::SpaceId,
                    SpaceSlug::RetainedAt,
                    SpaceSlug::CreatedAt,
                    SpaceSlug::UpdatedAt,
                ])
                .values_panic([
                    tenant_id.into(),
                    slug.into(),
                    space_id.into(),
                    Option::<DateTime<FixedOffset>>::None.into(),
                    now.into(),
                    now.into(),
                ]),
        )
        .await
}

async fn insert_departure_notice(
    fixture: &Fixture,
    agent_id: Uuid,
    tenant_id: Uuid,
    space_id: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<sea_orm::ExecResult, DbErr> {
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(AgentDepartureNotice::Table)
                .columns([
                    AgentDepartureNotice::AgentId,
                    AgentDepartureNotice::TenantId,
                    AgentDepartureNotice::SpaceId,
                    AgentDepartureNotice::SpaceName,
                    AgentDepartureNotice::AgentName,
                    AgentDepartureNotice::SponsorName,
                    AgentDepartureNotice::Cause,
                    AgentDepartureNotice::ActorName,
                    AgentDepartureNotice::OccurredAt,
                ])
                .values_panic([
                    agent_id.into(),
                    tenant_id.into(),
                    space_id.into(),
                    "Team".into(),
                    "Scout".into(),
                    "Alice".into(),
                    "agent_removed".into(),
                    Option::<String>::None.into(),
                    now.into(),
                ]),
        )
        .await
}

fn assert_fk_error<T: Debug>(result: Result<T, DbErr>, label: &str) {
    assert!(
        matches!(
            &result,
            Err(error) if matches!(
                error.sql_err(),
                Some(SqlErr::ForeignKeyConstraintViolation(_))
            )
        ),
        "{label}: expected foreign key violation, got {result:?}"
    );
}

#[tokio::test]
async fn member_knowledge_request_and_arrival_composite_foreign_keys_refuse_cross_tenant_links() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("postgres") {
        with_sqlite(async |fixture, _| verify_member_knowledge_request_arrival_fks(fixture).await)
            .await;
    }
    if env::var("LOREBAY_TEST_DATABASE").as_deref() != Ok("sqlite") {
        with_postgres(verify_member_knowledge_request_arrival_fks).await;
    }
}

async fn verify_member_knowledge_request_arrival_fks(fixture: &Fixture) {
    let refs = seed_mkr_refs(fixture).await;
    verify_member(fixture, &refs).await;
    verify_space_knowledge(fixture, &refs).await;
    verify_space_person_request(fixture, &refs).await;
    verify_space_request_hold(fixture, &refs).await;
    verify_space_hold_history(fixture, &refs).await;
    verify_request_attachment_spans(fixture, &refs).await;
    verify_space_knowledge_proposal(fixture, &refs).await;
    verify_space_knowledge_version(fixture, &refs).await;
    verify_space_agent_approval(fixture, &refs).await;
    verify_space_request_assignment(fixture, &refs).await;
    verify_space_request_rotation(fixture, &refs).await;
    verify_agent_arrival(fixture, &refs).await;
    verify_task_delete_no_action(fixture, &refs).await;
}

async fn seed_mkr_refs(fixture: &Fixture) -> MkrRefs {
    fixture.space().await;
    let other = other_tenant(fixture).await;
    let bob_a = seed_tenant_person(fixture, "bob").await;
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await
    .unwrap();
    let space_a = super::helpers::space_uuid(&fixture.state, &fixture.person, SPACE).await;
    let space_b = super::helpers::space_uuid(&fixture.state, &other, SPACE).await;
    let space_a_empty = create_owned_space(fixture, &fixture.person, "Empty A", false).await;
    let space_b_empty = create_owned_space(fixture, &other, "Empty B", false).await;
    let task_b_idle = task_uuid_expr(
        &new_task(
            &fixture.state,
            &fixture.agent_named(&other, "B Scout").await,
            "Idle B",
        )
        .await,
    );
    let entry_a_pub = seed_pub_entry(fixture, &fixture.person, "MKR Entry A").await;
    let entry_a_pub2 = seed_pub_entry(fixture, &fixture.person, "MKR Entry A2").await;
    let entry_b_pub = seed_pub_entry(fixture, &other, "MKR Entry B").await;
    seed_mkr_requests(
        fixture,
        (&other, &bob_a),
        (space_a, space_a_empty, space_b, space_b_empty),
        task_b_idle,
        (entry_a_pub, entry_a_pub2, entry_b_pub),
    )
    .await
}

async fn seed_mkr_requests(
    fixture: &Fixture,
    (other, bob_a): (&Caller, &Caller),
    (space_a, space_a_empty, space_b, space_b_empty): (Uuid, Uuid, Uuid, Uuid),
    task_b_idle: SimpleExpr,
    (entry_a_pub, entry_a_pub2, entry_b_pub): (Uuid, Uuid, Uuid),
) -> MkrRefs {
    let task_a_req = fixture.task("Task A Req").await;
    let req_a_pending = submit_task_proposal(fixture, &task_a_req, "MKR Pending").await;
    let task_a_del_created = fixture.task("Task A Del").await;
    let _ = submit_task_proposal(fixture, &task_a_del_created, "MKR Del").await;
    let req_a_resolved = seed_resolved_question(fixture, &fixture.person, SPACE).await;
    let req_b_unheld = seed_pending_question(fixture, other, SPACE).await;
    seed_unpub_entry_b(fixture, other).await;
    let req_a_hold = seed_beaten_hold(fixture).await;
    let (prop_a, req_a_approved) =
        seed_proposal_and_version(fixture, bob_a, entry_a_pub, entry_a_pub2).await;
    let req_a_join = seed_agent_approval(fixture).await;
    let req_a_handoff = seed_handoff_assignment(fixture).await;
    let now = Utc::now().fixed_offset();
    let arrival_a = Uuid::now_v7();
    let mut refs = MkrRefs {
        now,
        tenant_a: fixture.person.tenant_id.parse().unwrap(),
        space_a,
        space_a_empty,
        space_b,
        space_b_empty,
        person_a: fixture.person.person_id.parse().unwrap(),
        person_a2: bob_a.person_id.parse().unwrap(),
        person_b: other.person_id.parse().unwrap(),
        task_a: task_uuid_expr(&task_a_req),
        task_a_del: task_uuid_expr(&task_a_del_created),
        task_b_idle,
        entry_a_pub,
        entry_a_pub2,
        entry_b_pub,
        req_a_pending,
        req_a_resolved,
        req_a_hold,
        req_a_approved,
        req_a_join,
        req_a_handoff,
        req_b_unheld,
        prop_a,
        arrival_a,
    };
    seed_arrival_a(fixture, &mut refs).await;
    refs
}

fn task_uuid_expr(task: &CreatedTask) -> SimpleExpr {
    let random_id = decode_task_id(task.task_id.expose()).unwrap();
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(SpaceTask::Id)
                .from(SpaceTask::Table)
                .and_where(Expr::col(SpaceTask::RandomId).eq(random_id))
                .to_owned()
                .into(),
        ),
    )
}

async fn seed_tenant_person(fixture: &Fixture, name: &str) -> Caller {
    let id = Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &id,
                PersonDetails::new(name.into(), name.into())?,
            )
            .await
        })
        .await
        .unwrap();
    Caller {
        person_id: id,
        ..fixture.person.clone()
    }
}

async fn create_owned_space(
    fixture: &Fixture,
    caller: &Caller,
    name: &str,
    approval_required: bool,
) -> Uuid {
    let mut input = NewSpace::new(name.into(), None).unwrap();
    if approval_required {
        input = input.agent_joining(true, SpaceRole::Viewer).unwrap();
    }
    create_space_as_owner(&fixture.state, caller, input)
        .await
        .unwrap()
        .id
        .parse()
        .unwrap()
}

async fn seed_pub_entry(fixture: &Fixture, caller: &Caller, path: &str) -> Uuid {
    let outcome = fixture
        .state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                caller,
                SPACE,
                NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Body".into())?,
            )
            .await
        })
        .await
        .unwrap();
    let created = match outcome {
        KnowledgeWriteOutcome::Direct(created) => Some(created),
        KnowledgeWriteOutcome::Proposed(_) => None,
    }
    .unwrap();
    created.entry.id.parse().unwrap()
}

async fn seed_unpub_entry_b(fixture: &Fixture, other: &Caller) {
    let scout_b = fixture.agent_named(other, "Unpub B Scout").await;
    let entry =
        NewKnowledgeEntry::new("Unpub B".into(), None, "Summary".into(), "Content".into()).unwrap();
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &scout_b,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry,
                    rationale: Some("Unpublished".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
}

pub(super) async fn submit_task_proposal(
    fixture: &Fixture,
    task: &CreatedTask,
    path: &str,
) -> Uuid {
    let entry =
        NewKnowledgeEntry::new(path.into(), None, "Summary".into(), "Content".into()).unwrap();
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Task(target(task)),
                PersonRequestContent::Create {
                    entry,
                    rationale: Some("From task".into()),
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request
        .details
        .id
        .parse()
        .unwrap()
}

async fn seed_pending_question(fixture: &Fixture, caller: &Caller, space: &str) -> Uuid {
    let agent = if caller.tenant_id == fixture.person.tenant_id {
        fixture.agent.clone()
    } else {
        fixture.agent_named(caller, "B Question Scout").await
    };
    fixture
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &agent,
                space,
                serde_json::from_value(json!({
                    "to": caller.person_id,
                    "question": "Pending?",
                    "wait": false
                }))
                .map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await
        .unwrap()
        .request
        .details
        .id
        .parse()
        .unwrap()
}

async fn seed_resolved_question(fixture: &Fixture, caller: &Caller, space: &str) -> Uuid {
    let id = seed_pending_question(fixture, caller, space).await;
    fixture
        .state
        .run_write(async |write| {
            answer_request(
                write,
                caller,
                space,
                &id.to_string(),
                RequestAnswer {
                    text: Some("Resolved".into()),
                    ..RequestAnswer::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    id
}

pub(super) async fn seed_beaten_hold(fixture: &Fixture) -> Uuid {
    let payload = json!({
        "to": fixture.person.person_id,
        "question": "Hold?",
        "options": [{"label": "A", "recommended": true}],
        "wait": false
    });
    let opened = fixture
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &fixture.agent,
                SPACE,
                serde_json::from_value(payload).map_err(anyhow::Error::from)?,
            )
            .await
        })
        .await
        .unwrap();
    let req_id = opened.request.details.id;
    let words = serde_json::to_value(opened.request.details.words.unwrap()).unwrap();
    let option = words["options"][0]["id"].as_str().unwrap().to_owned();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..fixture.person.clone()
    };
    let held = answer_hold(
        fixture,
        &web,
        &req_id,
        RequestAnswer {
            option: Some(option),
            hold: Some(true),
            ..RequestAnswer::default()
        },
    )
    .await;
    let hold_id = held.request.details.hold.unwrap().id;
    answer_hold(
        fixture,
        &fixture.person,
        &req_id,
        RequestAnswer {
            text: Some("Beat".into()),
            held: Some(hold_id),
            ..RequestAnswer::default()
        },
    )
    .await;
    req_id.parse().unwrap()
}

async fn answer_hold(
    fixture: &Fixture,
    caller: &Caller,
    req_id: &str,
    answer: RequestAnswer,
) -> lorebay_core::DecidedRequest {
    fixture
        .state
        .run_write(async |write| answer_request(write, caller, SPACE, req_id, answer).await)
        .await
        .unwrap()
}

async fn seed_proposal_and_version(
    fixture: &Fixture,
    bob_a: &Caller,
    entry_a_pub: Uuid,
    entry_a_pub2: Uuid,
) -> (Uuid, Uuid) {
    let prop = submit_change_proposal(fixture, entry_a_pub2, "Revised").await;
    let prop_id = prop.proposal_ids[0].clone();
    let req_id = prop.person_request.details.id;
    fixture
        .state
        .run_write(async |write| {
            revise_person_request(
                write,
                &fixture.agent,
                SPACE,
                &req_id,
                PersonRequestRevision {
                    goal: None,
                    proposal_id: prop_id.clone(),
                    changes: Some(KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        Some("Revised summary".into()),
                        None,
                        None,
                    )?),
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap();
    let (latest, _) = read_person_request_by_proposal_id(&fixture.state, &fixture.person, &prop_id)
        .await
        .unwrap();
    let hash = latest.details.proposals[0].hash.clone();
    let dup = KnowledgeTarget::from_reference(entry_a_pub.to_string()).unwrap();
    let rej =
        PersonRequestRejection::new(hash, Some(DeclineReason::Duplicate), Some(dup), None).unwrap();
    fixture
        .state
        .run_write(async |write| reject_person_request(write, bob_a, SPACE, &prop_id, rej).await)
        .await
        .unwrap();
    let ver_sub = submit_change_proposal(fixture, entry_a_pub, "Approved").await;
    let ver_prop = ver_sub.proposal_ids[0].clone();
    let ver_hash = ver_sub.person_request.details.proposals[0].hash.clone();
    fixture
        .state
        .run_write(async |write| {
            approve_person_request(write, bob_a, SPACE, &ver_prop, (ver_hash, None)).await
        })
        .await
        .unwrap();
    (
        prop_id.parse().unwrap(),
        ver_sub.person_request.details.id.parse().unwrap(),
    )
}

async fn submit_change_proposal(
    fixture: &Fixture,
    entry_id: Uuid,
    summary: &str,
) -> lorebay_core::SubmittedPersonRequest {
    fixture
        .state
        .run_write(async |write| {
            submit_person_request(
                write,
                &fixture.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::from_reference(entry_id.to_string())?,
                        1,
                    )?,
                    changes: KnowledgeChanges::new(
                        None,
                        DisplayNameChange::Keep,
                        Some(summary.into()),
                        None,
                        None,
                    )?,
                    rationale: Some("Update entry".into()),
                },
            )
            .await
        })
        .await
        .unwrap()
}

async fn seed_agent_approval(fixture: &Fixture) -> Uuid {
    let space_id = create_owned_space(fixture, &fixture.person, "Approval A", true).await;
    let slug = read_space(&fixture.state, &fixture.person, &space_id.to_string())
        .await
        .unwrap()
        .slug;
    let joiner = fixture
        .agent_named(&fixture.person, "Approval Joiner")
        .await;
    fixture.join_agent(&joiner, &slug).await;
    let req_id = read_agent_admissions(&fixture.state, &fixture.person, joiner.agent().unwrap())
        .await
        .unwrap()
        .into_iter()
        .find(|row| row.state == "pending")
        .unwrap()
        .request
        .unwrap();
    decide_agent_join(&fixture.state, &fixture.person, &req_id, true)
        .await
        .unwrap();
    req_id.parse().unwrap()
}

pub(super) async fn seed_handoff_assignment(fixture: &Fixture) -> Uuid {
    let carol = seed_tenant_person(fixture, "carol").await;
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "carol",
        SpaceRole::Admin,
    )
    .await
    .unwrap();
    let mut found = None;
    for idx in 0..3 {
        let entry = NewKnowledgeEntry::new(
            format!("Handoff {idx}"),
            None,
            "Summary".into(),
            "Content".into(),
        )
        .unwrap();
        let req = fixture
            .state
            .run_write(async |write| {
                submit_person_request(
                    write,
                    &fixture.agent,
                    PersonRequestSource::Space(SPACE),
                    PersonRequestContent::Create {
                        entry,
                        rationale: Some("Rotate".into()),
                    },
                )
                .await
            })
            .await
            .unwrap()
            .person_request;
        if req.details.waits_on.as_ref().map(|p| p.id.as_str()) == Some(carol.person_id.as_str()) {
            change_space_member_role(
                &fixture.state,
                &fixture.person,
                SPACE,
                "carol",
                SpaceRole::Viewer,
            )
            .await
            .unwrap();
            found = Some(req.details.id.parse().unwrap());
            break;
        }
    }
    found.unwrap()
}

async fn seed_arrival_a(fixture: &Fixture, refs: &mut MkrRefs) {
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(AgentArrival::Table)
                .columns([
                    AgentArrival::Id,
                    AgentArrival::TenantId,
                    AgentArrival::Seq,
                    AgentArrival::SpaceId,
                    AgentArrival::AgentId,
                    AgentArrival::PersonId,
                    AgentArrival::Kind,
                    AgentArrival::Route,
                    AgentArrival::RequestId,
                    AgentArrival::TaskId,
                    AgentArrival::ActorPersonId,
                    AgentArrival::TargetSignInId,
                    AgentArrival::TargetSessionKey,
                    AgentArrival::Acknowledged,
                    AgentArrival::CreatedAt,
                ])
                .values_panic([
                    refs.arrival_a.into(),
                    refs.tenant_a.into(),
                    9001_i64.into(),
                    refs.space_a.into(),
                    Option::<Uuid>::None.into(),
                    refs.person_a.into(),
                    "request".into(),
                    "person".into(),
                    refs.req_a_pending.into(),
                    refs.task_a.clone(),
                    refs.person_a.into(),
                    Option::<Uuid>::None.into(),
                    Option::<String>::None.into(),
                    false.into(),
                    refs.now.into(),
                ]),
        )
        .await
        .unwrap();
}

async fn verify_member(fixture: &Fixture, refs: &MkrRefs) {
    for (col, val, label) in [
        (
            Member::SpaceId,
            refs.space_b_empty,
            "member update space_id",
        ),
        (Member::AccountId, refs.person_b, "member update account_id"),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(Member::Table)
                .value(col, val)
                .and_where(Expr::col(Member::SpaceId).eq(refs.space_a))
                .and_where(Expr::col(Member::AccountId).eq(refs.person_a2)),
            label,
        )
        .await;
    }
    for (space, person, label) in [
        (refs.space_b_empty, refs.person_a, "member insert space_id"),
        (refs.space_a, refs.person_b, "member insert account_id"),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(Member::Table)
                .columns([
                    Member::Id,
                    Member::TenantId,
                    Member::SpaceId,
                    Member::AccountId,
                    Member::State,
                    Member::Role,
                    Member::OwnRole,
                    Member::ContextRevision,
                    Member::CreatedAt,
                    Member::UpdatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    space.into(),
                    person.into(),
                    "active".into(),
                    "viewer".into(),
                    "viewer".into(),
                    Uuid::now_v7().into(),
                    refs.now.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_space_knowledge(fixture: &Fixture, refs: &MkrRefs) {
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceKnowledge::Table)
            .value(SpaceKnowledge::SpaceId, refs.space_b_empty)
            .and_where(Expr::col(SpaceKnowledge::Id).eq(refs.entry_a_pub)),
        "space_knowledge update space_id",
    )
    .await;
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpaceKnowledge::Table)
            .columns([
                SpaceKnowledge::Id,
                SpaceKnowledge::TenantId,
                SpaceKnowledge::SpaceId,
                SpaceKnowledge::Number,
                SpaceKnowledge::LinkToken,
                SpaceKnowledge::Path,
                SpaceKnowledge::PathKey,
                SpaceKnowledge::Rule,
                SpaceKnowledge::CreatedAt,
                SpaceKnowledge::UpdatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                refs.space_b_empty.into(),
                99_i64.into(),
                next_link_token('k').into(),
                "Cross".into(),
                "cross".into(),
                false.into(),
                refs.now.into(),
                refs.now.into(),
            ]),
        "space_knowledge insert space_id",
    )
    .await;
}

async fn verify_space_person_request(fixture: &Fixture, refs: &MkrRefs) {
    for (row, col, val, label) in [
        (
            refs.req_a_pending,
            SpacePersonRequest::SpaceId,
            SimpleExpr::Value(refs.space_b_empty.into()),
            "spr update space_id",
        ),
        (
            refs.req_a_pending,
            SpacePersonRequest::RequestedBy,
            SimpleExpr::Value(refs.person_b.into()),
            "spr update requested_by",
        ),
        (
            refs.req_a_pending,
            SpacePersonRequest::FromTaskId,
            refs.task_b_idle.clone(),
            "spr update from_task_id",
        ),
        (
            refs.req_a_pending,
            SpacePersonRequest::OpenTaskId,
            refs.task_b_idle.clone(),
            "spr update open_task_id",
        ),
        (
            refs.req_a_pending,
            SpacePersonRequest::WaitsOn,
            SimpleExpr::Value(refs.person_b.into()),
            "spr update waits_on",
        ),
        (
            refs.req_a_resolved,
            SpacePersonRequest::DecidedBy,
            SimpleExpr::Value(refs.person_b.into()),
            "spr update decided_by",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpacePersonRequest::Table)
                .value(col, val)
                .and_where(Expr::col(SpacePersonRequest::Id).eq(row)),
            label,
        )
        .await;
    }
    verify_space_person_request_inserts(fixture, refs).await;
}

async fn verify_space_person_request_inserts(fixture: &Fixture, refs: &MkrRefs) {
    for (idx, (targets, label)) in spr_insert_cases(refs).into_iter().enumerate() {
        insert_cross_person_request(fixture, refs, idx as i64, targets, label).await;
    }
}

type SprTargets = (
    Uuid,
    Uuid,
    Option<SimpleExpr>,
    Option<SimpleExpr>,
    Option<Uuid>,
    Option<Uuid>,
);

fn spr_insert_cases(refs: &MkrRefs) -> [(SprTargets, &'static str); 6] {
    [
        (
            (refs.space_b_empty, refs.person_a, None, None, None, None),
            "spr insert space_id",
        ),
        (
            (refs.space_a, refs.person_b, None, None, None, None),
            "spr insert requested_by",
        ),
        (
            (
                refs.space_a,
                refs.person_a,
                Some(refs.task_b_idle.clone()),
                None,
                None,
                None,
            ),
            "spr insert from_task_id",
        ),
        (
            (
                refs.space_a,
                refs.person_a,
                None,
                Some(refs.task_b_idle.clone()),
                None,
                None,
            ),
            "spr insert open_task_id",
        ),
        (
            (
                refs.space_a,
                refs.person_a,
                None,
                None,
                Some(refs.person_b),
                None,
            ),
            "spr insert waits_on",
        ),
        (
            (
                refs.space_a,
                refs.person_a,
                None,
                None,
                None,
                Some(refs.person_b),
            ),
            "spr insert decided_by",
        ),
    ]
}

async fn insert_cross_person_request(
    fixture: &Fixture,
    refs: &MkrRefs,
    idx: i64,
    (space, req_by, from_t, open_t, waits, decided): SprTargets,
    label: &str,
) {
    let (status, decided_at) = if decided.is_some() {
        ("resolved", Some(refs.now))
    } else {
        ("pending", None)
    };
    let null_expr = || SimpleExpr::Value(Option::<Uuid>::None.into());
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpacePersonRequest::Table)
            .columns([
                SpacePersonRequest::Id,
                SpacePersonRequest::TenantId,
                SpacePersonRequest::SpaceId,
                SpacePersonRequest::Number,
                SpacePersonRequest::LinkToken,
                SpacePersonRequest::RequestedBy,
                SpacePersonRequest::FromTaskId,
                SpacePersonRequest::OpenTaskId,
                SpacePersonRequest::WaitsOn,
                SpacePersonRequest::Status,
                SpacePersonRequest::Kind,
                SpacePersonRequest::DecidedBy,
                SpacePersonRequest::DecidedAt,
                SpacePersonRequest::CreatedAt,
                SpacePersonRequest::TargetVersion,
                SpacePersonRequest::Blocking,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                space.into(),
                (9000 + idx).into(),
                format!("{:08}", 9000 + idx).into(),
                req_by.into(),
                from_t.unwrap_or_else(null_expr),
                open_t.unwrap_or_else(null_expr),
                waits.into(),
                status.into(),
                "knowledge".into(),
                decided.into(),
                decided_at.into(),
                refs.now.into(),
                1_i64.into(),
                false.into(),
            ]),
        label,
    )
    .await;
}

async fn verify_space_hold_history(fixture: &Fixture, refs: &MkrRefs) {
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpaceHold::Table)
            .columns([
                SpaceHold::Id,
                SpaceHold::TenantId,
                SpaceHold::SpaceId,
                SpaceHold::Reason,
                SpaceHold::Values,
                SpaceHold::SetAt,
                SpaceHold::StartedAt,
                SpaceHold::DbStartedAt,
                SpaceHold::CreatedAt,
                SpaceHold::UpdatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                refs.space_b.into(),
                "maintenance".into(),
                serde_json::json!({}).into(),
                refs.now.into(),
                refs.now.into(),
                refs.now.into(),
                refs.now.into(),
                refs.now.into(),
            ]),
        "space holds cannot link to another tenant's space",
    )
    .await;
}

async fn verify_request_attachment_spans(fixture: &Fixture, refs: &MkrRefs) {
    for (request, space) in [
        (refs.req_a_hold, refs.space_b),
        (refs.req_b_unheld, refs.space_a),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceRequestAttachmentSpan::Table)
                .columns([
                    SpaceRequestAttachmentSpan::Id,
                    SpaceRequestAttachmentSpan::TenantId,
                    SpaceRequestAttachmentSpan::RequestId,
                    SpaceRequestAttachmentSpan::SpaceId,
                    SpaceRequestAttachmentSpan::AttachedAt,
                    SpaceRequestAttachmentSpan::DbAttachedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    request.into(),
                    space.into(),
                    refs.now.into(),
                    refs.now.into(),
                ]),
            "request attachment spans cannot link across tenants",
        )
        .await;
    }
}

async fn verify_space_request_hold(fixture: &Fixture, refs: &MkrRefs) {
    for (col, val, label) in [
        (
            SpaceRequestHold::SpaceId,
            refs.space_b_empty,
            "hold update space_id",
        ),
        (
            SpaceRequestHold::RequestId,
            refs.req_b_unheld,
            "hold update request_id",
        ),
        (
            SpaceRequestHold::HolderPersonId,
            refs.person_b,
            "hold update holder_person_id",
        ),
        (
            SpaceRequestHold::BeatenBy,
            refs.person_b,
            "hold update beaten_by",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceRequestHold::Table)
                .value(col, val)
                .and_where(Expr::col(SpaceRequestHold::RequestId).eq(refs.req_a_hold)),
            label,
        )
        .await;
    }
    verify_space_request_hold_inserts(fixture, refs).await;
}

async fn verify_space_request_hold_inserts(fixture: &Fixture, refs: &MkrRefs) {
    let cases = [
        (
            Some(refs.space_b_empty),
            refs.req_a_pending,
            refs.person_a,
            None,
            "hold insert space_id",
        ),
        (
            Some(refs.space_a),
            refs.req_b_unheld,
            refs.person_a,
            None,
            "hold insert request_id",
        ),
        (
            Some(refs.space_a),
            refs.req_a_pending,
            refs.person_b,
            None,
            "hold insert holder",
        ),
        (
            Some(refs.space_a),
            refs.req_a_pending,
            refs.person_a,
            Some(refs.person_b),
            "hold insert beaten_by",
        ),
    ];
    for (space, req, holder, beaten, label) in cases {
        insert_cross_hold(fixture, refs, (space, req, holder, beaten), label).await;
    }
}

async fn insert_cross_hold(
    fixture: &Fixture,
    refs: &MkrRefs,
    (space, req, holder, beaten): (Option<Uuid>, Uuid, Uuid, Option<Uuid>),
    label: &str,
) {
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpaceRequestHold::Table)
            .columns([
                SpaceRequestHold::Id,
                SpaceRequestHold::TenantId,
                SpaceRequestHold::SpaceId,
                SpaceRequestHold::RequestId,
                SpaceRequestHold::HolderPersonId,
                SpaceRequestHold::OptionId,
                SpaceRequestHold::Kind,
                SpaceRequestHold::Channel,
                SpaceRequestHold::State,
                SpaceRequestHold::DeadlineAt,
                SpaceRequestHold::BeatenBy,
                SpaceRequestHold::CreatedAt,
                SpaceRequestHold::AppCreatedAt,
                SpaceRequestHold::ResumeLeaseMs,
                SpaceRequestHold::UpdatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                space.into(),
                req.into(),
                holder.into(),
                Uuid::now_v7().into(),
                "pick".into(),
                "web".into(),
                if beaten.is_some() { "beaten" } else { "held" }.into(),
                refs.now.into(),
                beaten.into(),
                refs.now.into(),
                refs.now.into(),
                1_800_000_i64.into(),
                refs.now.into(),
            ]),
        label,
    )
    .await;
}

async fn verify_space_knowledge_proposal(fixture: &Fixture, refs: &MkrRefs) {
    for (col, val, label) in [
        (
            SpaceKnowledgeProposal::SpaceId,
            refs.space_b_empty,
            "skp update space_id",
        ),
        (
            SpaceKnowledgeProposal::RequestId,
            refs.req_b_unheld,
            "skp update request_id",
        ),
        (
            SpaceKnowledgeProposal::KnowledgeId,
            refs.entry_b_pub,
            "skp update knowledge_id",
        ),
        (
            SpaceKnowledgeProposal::DeclineDuplicateOf,
            refs.entry_b_pub,
            "skp update dup_of",
        ),
        (
            SpaceKnowledgeProposal::RequestedBy,
            refs.person_b,
            "skp update requested_by",
        ),
        (
            SpaceKnowledgeProposal::RevisedBy,
            refs.person_b,
            "skp update revised_by",
        ),
        (
            SpaceKnowledgeProposal::DecidedBy,
            refs.person_b,
            "skp update decided_by",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceKnowledgeProposal::Table)
                .value(col, val)
                .and_where(Expr::col(SpaceKnowledgeProposal::Id).eq(refs.prop_a)),
            label,
        )
        .await;
    }
    verify_space_knowledge_proposal_inserts(fixture, refs).await;
    verify_space_knowledge_proposal_held_edit_by(fixture, refs).await;
}

async fn verify_space_knowledge_proposal_held_edit_by(fixture: &Fixture, refs: &MkrRefs) {
    // Pending row with both held columns populated so the CHECK constraint cannot mask the FK.
    let pending_id = Uuid::now_v7();
    fixture
        .database
        .execute(
            Query::insert()
                .into_table(SpaceKnowledgeProposal::Table)
                .columns([
                    SpaceKnowledgeProposal::Id,
                    SpaceKnowledgeProposal::TenantId,
                    SpaceKnowledgeProposal::SpaceId,
                    SpaceKnowledgeProposal::RequestId,
                    SpaceKnowledgeProposal::Action,
                    SpaceKnowledgeProposal::KnowledgeId,
                    SpaceKnowledgeProposal::ClearDisplayName,
                    SpaceKnowledgeProposal::Revision,
                    SpaceKnowledgeProposal::NewPath,
                    SpaceKnowledgeProposal::NewSummary,
                    SpaceKnowledgeProposal::NewContent,
                    SpaceKnowledgeProposal::RequestedBy,
                    SpaceKnowledgeProposal::Status,
                    SpaceKnowledgeProposal::HeldEdit,
                    SpaceKnowledgeProposal::HeldEditBy,
                    SpaceKnowledgeProposal::CreatedAt,
                ])
                .values_panic([
                    pending_id.into(),
                    refs.tenant_a.into(),
                    refs.space_a.into(),
                    refs.req_a_pending.into(),
                    "create".into(),
                    refs.entry_a_pub.into(),
                    false.into(),
                    1_i64.into(),
                    "held-fk".into(),
                    "s".into(),
                    "c".into(),
                    refs.person_a.into(),
                    "pending".into(),
                    serde_json::json!({}).into(),
                    refs.person_a.into(),
                    refs.now.into(),
                ]),
        )
        .await
        .unwrap();
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceKnowledgeProposal::Table)
            .value(SpaceKnowledgeProposal::HeldEditBy, refs.person_b)
            .and_where(Expr::col(SpaceKnowledgeProposal::Id).eq(pending_id)),
        "skp update held_edit_by",
    )
    .await;
}

async fn verify_space_knowledge_proposal_inserts(fixture: &Fixture, refs: &MkrRefs) {
    for (targets, people, label) in skp_insert_cases(refs) {
        insert_cross_knowledge_proposal(fixture, refs, targets, people, label).await;
    }
}

type SkpCase = ((Uuid, Uuid, Uuid, Uuid), (Uuid, Uuid, Uuid), &'static str);

fn skp_insert_cases(refs: &MkrRefs) -> [SkpCase; 7] {
    let base = (
        refs.space_a,
        refs.req_a_pending,
        refs.entry_a_pub,
        refs.entry_a_pub2,
    );
    let people = (refs.person_a, refs.person_a, refs.person_a);
    [
        (
            (refs.space_b_empty, base.1, base.2, base.3),
            people,
            "skp insert space_id",
        ),
        (
            (base.0, refs.req_b_unheld, base.2, base.3),
            people,
            "skp insert request_id",
        ),
        (
            (base.0, base.1, refs.entry_b_pub, base.3),
            people,
            "skp insert knowledge_id",
        ),
        (
            (base.0, base.1, base.2, refs.entry_b_pub),
            people,
            "skp insert dup_of",
        ),
        (
            base,
            (refs.person_b, people.1, people.2),
            "skp insert requested_by",
        ),
        (
            base,
            (people.0, refs.person_b, people.2),
            "skp insert revised_by",
        ),
        (
            base,
            (people.0, people.1, refs.person_b),
            "skp insert decided_by",
        ),
    ]
}

async fn insert_cross_knowledge_proposal(
    fixture: &Fixture,
    refs: &MkrRefs,
    (space, req, entry, dup): (Uuid, Uuid, Uuid, Uuid),
    (req_by, rev_by, dec_by): (Uuid, Uuid, Uuid),
    label: &str,
) {
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpaceKnowledgeProposal::Table)
            .columns([
                SpaceKnowledgeProposal::Id,
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::SpaceId,
                SpaceKnowledgeProposal::RequestId,
                SpaceKnowledgeProposal::Action,
                SpaceKnowledgeProposal::KnowledgeId,
                SpaceKnowledgeProposal::ClearDisplayName,
                SpaceKnowledgeProposal::Revision,
                SpaceKnowledgeProposal::RevisedBy,
                SpaceKnowledgeProposal::RevisedAt,
                SpaceKnowledgeProposal::NewPath,
                SpaceKnowledgeProposal::NewSummary,
                SpaceKnowledgeProposal::NewContent,
                SpaceKnowledgeProposal::RequestedBy,
                SpaceKnowledgeProposal::Status,
                SpaceKnowledgeProposal::DecidedBy,
                SpaceKnowledgeProposal::DecidedAt,
                SpaceKnowledgeProposal::DeclineReason,
                SpaceKnowledgeProposal::DeclineDuplicateOf,
                SpaceKnowledgeProposal::CreatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                space.into(),
                req.into(),
                "create".into(),
                entry.into(),
                false.into(),
                1_i64.into(),
                rev_by.into(),
                refs.now.into(),
                "x".into(),
                "s".into(),
                "c".into(),
                req_by.into(),
                "rejected".into(),
                dec_by.into(),
                refs.now.into(),
                "duplicate".into(),
                dup.into(),
                refs.now.into(),
            ]),
        label,
    )
    .await;
}

fn unpub_entry_b_expr(space_b: Uuid) -> SimpleExpr {
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(SpaceKnowledge::Id)
                .from(SpaceKnowledge::Table)
                .and_where(Expr::col(SpaceKnowledge::SpaceId).eq(space_b))
                .and_where(Expr::col(SpaceKnowledge::LatestVersion).is_null())
                .to_owned()
                .into(),
        ),
    )
}

async fn verify_space_knowledge_version(fixture: &Fixture, refs: &MkrRefs) {
    let entry_b_unpub = unpub_entry_b_expr(refs.space_b);
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceKnowledgeVersion::Table)
            .value(SpaceKnowledgeVersion::KnowledgeId, entry_b_unpub.clone())
            .and_where(Expr::col(SpaceKnowledgeVersion::PersonRequestId).eq(refs.req_a_approved)),
        "skv update knowledge_id",
    )
    .await;
    for (col, val, label) in [
        (
            SpaceKnowledgeVersion::AppliedBy,
            refs.person_b,
            "skv update applied_by",
        ),
        (
            SpaceKnowledgeVersion::PersonRequestId,
            refs.req_b_unheld,
            "skv update person_request_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceKnowledgeVersion::Table)
                .value(col, val)
                .and_where(
                    Expr::col(SpaceKnowledgeVersion::PersonRequestId).eq(refs.req_a_approved),
                ),
            label,
        )
        .await;
    }
    verify_space_knowledge_version_inserts(fixture, refs, entry_b_unpub).await;
}

async fn verify_space_knowledge_version_inserts(
    fixture: &Fixture,
    refs: &MkrRefs,
    entry_b_unpub: SimpleExpr,
) {
    for (entry_expr, applied_by, req_id, label) in [
        (
            entry_b_unpub,
            refs.person_a,
            Some(refs.req_a_approved),
            "skv insert knowledge_id",
        ),
        (
            SimpleExpr::Value(refs.entry_a_pub.into()),
            refs.person_b,
            Some(refs.req_a_approved),
            "skv insert applied_by",
        ),
        (
            SimpleExpr::Value(refs.entry_a_pub.into()),
            refs.person_a,
            Some(refs.req_b_unheld),
            "skv insert person_request_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceKnowledgeVersion::Table)
                .columns([
                    SpaceKnowledgeVersion::Id,
                    SpaceKnowledgeVersion::TenantId,
                    SpaceKnowledgeVersion::KnowledgeId,
                    SpaceKnowledgeVersion::Version,
                    SpaceKnowledgeVersion::Kind,
                    SpaceKnowledgeVersion::Path,
                    SpaceKnowledgeVersion::PathKey,
                    SpaceKnowledgeVersion::Content,
                    SpaceKnowledgeVersion::Summary,
                    SpaceKnowledgeVersion::Rule,
                    SpaceKnowledgeVersion::AppliedBy,
                    SpaceKnowledgeVersion::PersonRequestId,
                    SpaceKnowledgeVersion::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    entry_expr,
                    99_i64.into(),
                    "content".into(),
                    "guide".into(),
                    "guide".into(),
                    "Body".into(),
                    "Summary".into(),
                    false.into(),
                    applied_by.into(),
                    req_id.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

fn member_id_expr(space_id: Uuid, person_id: Uuid) -> SimpleExpr {
    SimpleExpr::SubQuery(
        None,
        Box::new(
            Query::select()
                .column(Member::Id)
                .from(Member::Table)
                .and_where(Expr::col(Member::SpaceId).eq(space_id))
                .and_where(Expr::col(Member::AccountId).eq(person_id))
                .and_where(Expr::col(Member::AgentId).is_null())
                .to_owned()
                .into(),
        ),
    )
}

async fn verify_space_agent_approval(fixture: &Fixture, refs: &MkrRefs) {
    let member_b_expr = member_id_expr(refs.space_b, refs.person_b);
    let member_a_expr = member_id_expr(refs.space_a, refs.person_a);
    exec_fk_error(
        fixture,
        Query::update()
            .table(SpaceAgentApproval::Table)
            .value(SpaceAgentApproval::MemberId, member_b_expr.clone())
            .and_where(Expr::col(SpaceAgentApproval::RequestId).eq(refs.req_a_join)),
        "saa update member_id",
    )
    .await;
    for (col, val, label) in [
        (
            SpaceAgentApproval::RequestId,
            refs.req_b_unheld,
            "saa update request_id",
        ),
        (
            SpaceAgentApproval::PersonId,
            refs.person_b,
            "saa update person_id",
        ),
        (
            SpaceAgentApproval::DecidedBy,
            refs.person_b,
            "saa update decided_by",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceAgentApproval::Table)
                .value(col, val)
                .and_where(Expr::col(SpaceAgentApproval::RequestId).eq(refs.req_a_join)),
            label,
        )
        .await;
    }
    verify_space_agent_approval_inserts(fixture, refs, member_a_expr, member_b_expr).await;
}

async fn verify_space_agent_approval_inserts(
    fixture: &Fixture,
    refs: &MkrRefs,
    member_a_expr: SimpleExpr,
    member_b_expr: SimpleExpr,
) {
    let cases = [
        (
            refs.req_b_unheld,
            member_a_expr.clone(),
            refs.person_a,
            None,
            "saa insert request_id",
        ),
        (
            refs.req_a_pending,
            member_b_expr,
            refs.person_a,
            None,
            "saa insert member_id",
        ),
        (
            refs.req_a_pending,
            member_a_expr.clone(),
            refs.person_b,
            None,
            "saa insert person_id",
        ),
        (
            refs.req_a_pending,
            member_a_expr,
            refs.person_a,
            Some(refs.person_b),
            "saa insert decided_by",
        ),
    ];
    for (req, mem_expr, person, decided, label) in cases {
        insert_cross_agent_approval(fixture, refs, (req, mem_expr, person, decided), label).await;
    }
}

async fn insert_cross_agent_approval(
    fixture: &Fixture,
    refs: &MkrRefs,
    (req, mem_expr, person, decided): (Uuid, SimpleExpr, Uuid, Option<Uuid>),
    label: &str,
) {
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(SpaceAgentApproval::Table)
            .columns([
                SpaceAgentApproval::Id,
                SpaceAgentApproval::TenantId,
                SpaceAgentApproval::RequestId,
                SpaceAgentApproval::MemberId,
                SpaceAgentApproval::PersonId,
                SpaceAgentApproval::State,
                SpaceAgentApproval::Origin,
                SpaceAgentApproval::DecidedBy,
                SpaceAgentApproval::DecidedAt,
                SpaceAgentApproval::CreatedAt,
                SpaceAgentApproval::UpdatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                req.into(),
                mem_expr,
                person.into(),
                if decided.is_some() {
                    "approved"
                } else {
                    "pending"
                }
                .into(),
                "lead".into(),
                decided.into(),
                decided.map(|_| refs.now).into(),
                refs.now.into(),
                refs.now.into(),
            ]),
        label,
    )
    .await;
}

async fn verify_space_request_assignment(fixture: &Fixture, refs: &MkrRefs) {
    for (col, val, label) in [
        (
            SpaceRequestAssignment::RequestId,
            refs.req_b_unheld,
            "sra update request_id",
        ),
        (
            SpaceRequestAssignment::FromPersonId,
            refs.person_b,
            "sra update from_person_id",
        ),
        (
            SpaceRequestAssignment::ToPersonId,
            refs.person_b,
            "sra update to_person_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceRequestAssignment::Table)
                .value(col, val)
                .and_where(Expr::col(SpaceRequestAssignment::RequestId).eq(refs.req_a_handoff)),
            label,
        )
        .await;
    }
    verify_space_request_assignment_inserts(fixture, refs).await;
}

async fn verify_space_request_assignment_inserts(fixture: &Fixture, refs: &MkrRefs) {
    for (req, from, to, label) in [
        (
            refs.req_b_unheld,
            Some(refs.person_a),
            Some(refs.person_a2),
            "sra insert request_id",
        ),
        (
            refs.req_a_pending,
            Some(refs.person_b),
            Some(refs.person_a),
            "sra insert from_person_id",
        ),
        (
            refs.req_a_pending,
            Some(refs.person_a),
            Some(refs.person_b),
            "sra insert to_person_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceRequestAssignment::Table)
                .columns([
                    SpaceRequestAssignment::Id,
                    SpaceRequestAssignment::TenantId,
                    SpaceRequestAssignment::RequestId,
                    SpaceRequestAssignment::FromPersonId,
                    SpaceRequestAssignment::ToPersonId,
                    SpaceRequestAssignment::Cause,
                    SpaceRequestAssignment::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    req.into(),
                    from.into(),
                    to.into(),
                    "role_changed".into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_space_request_rotation(fixture: &Fixture, refs: &MkrRefs) {
    for (col, val, label) in [
        (
            SpaceRequestRotation::SpaceId,
            refs.space_b_empty,
            "srr update space_id",
        ),
        (
            SpaceRequestRotation::LastPersonId,
            refs.person_b,
            "srr update last_person_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceRequestRotation::Table)
                .value(col, val)
                .and_where(Expr::col(SpaceRequestRotation::SpaceId).eq(refs.space_a)),
            label,
        )
        .await;
    }
    for (space, person, label) in [
        (refs.space_b_empty, refs.person_a, "srr insert space_id"),
        (
            refs.space_a_empty,
            refs.person_b,
            "srr insert last_person_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceRequestRotation::Table)
                .columns([
                    SpaceRequestRotation::SpaceId,
                    SpaceRequestRotation::TenantId,
                    SpaceRequestRotation::LastJoinedAt,
                    SpaceRequestRotation::LastPersonId,
                    SpaceRequestRotation::CreatedAt,
                    SpaceRequestRotation::UpdatedAt,
                ])
                .values_panic([
                    space.into(),
                    refs.tenant_a.into(),
                    refs.now.into(),
                    person.into(),
                    refs.now.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn verify_agent_arrival(fixture: &Fixture, refs: &MkrRefs) {
    for (col, val, label) in [
        (
            AgentArrival::SpaceId,
            SimpleExpr::Value(refs.space_b_empty.into()),
            "arrival update space_id",
        ),
        (
            AgentArrival::RequestId,
            SimpleExpr::Value(refs.req_b_unheld.into()),
            "arrival update request_id",
        ),
        (
            AgentArrival::TaskId,
            refs.task_b_idle.clone(),
            "arrival update task_id",
        ),
        (
            AgentArrival::PersonId,
            SimpleExpr::Value(refs.person_b.into()),
            "arrival update person_id",
        ),
        (
            AgentArrival::ActorPersonId,
            SimpleExpr::Value(refs.person_b.into()),
            "arrival update actor_person_id",
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(AgentArrival::Table)
                .value(col, val)
                .and_where(Expr::col(AgentArrival::Id).eq(refs.arrival_a)),
            label,
        )
        .await;
    }
    verify_agent_arrival_inserts(fixture, refs).await;
}

async fn verify_agent_arrival_inserts(fixture: &Fixture, refs: &MkrRefs) {
    let cases = [
        (
            (
                refs.space_b_empty,
                refs.req_a_pending,
                refs.task_a.clone(),
                refs.person_a,
                refs.person_a,
            ),
            "arrival insert space_id",
        ),
        (
            (
                refs.space_a,
                refs.req_b_unheld,
                refs.task_a.clone(),
                refs.person_a,
                refs.person_a,
            ),
            "arrival insert request_id",
        ),
        (
            (
                refs.space_a,
                refs.req_a_pending,
                refs.task_b_idle.clone(),
                refs.person_a,
                refs.person_a,
            ),
            "arrival insert task_id",
        ),
        (
            (
                refs.space_a,
                refs.req_a_pending,
                refs.task_a.clone(),
                refs.person_b,
                refs.person_a,
            ),
            "arrival insert person_id",
        ),
        (
            (
                refs.space_a,
                refs.req_a_pending,
                refs.task_a.clone(),
                refs.person_a,
                refs.person_b,
            ),
            "arrival insert actor_person_id",
        ),
    ];
    for (idx, (targets, label)) in cases.into_iter().enumerate() {
        insert_cross_arrival(fixture, refs, idx as i64, targets, label).await;
    }
    verify_agent_arrival_nonexistent_tenant(fixture, refs).await;
}

async fn insert_cross_arrival(
    fixture: &Fixture,
    refs: &MkrRefs,
    idx: i64,
    (space, req, task, person, actor): (Uuid, Uuid, SimpleExpr, Uuid, Uuid),
    label: &str,
) {
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(AgentArrival::Table)
            .columns([
                AgentArrival::Id,
                AgentArrival::TenantId,
                AgentArrival::Seq,
                AgentArrival::SpaceId,
                AgentArrival::AgentId,
                AgentArrival::PersonId,
                AgentArrival::Kind,
                AgentArrival::Route,
                AgentArrival::RequestId,
                AgentArrival::TaskId,
                AgentArrival::ActorPersonId,
                AgentArrival::Acknowledged,
                AgentArrival::CreatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                refs.tenant_a.into(),
                (9002 + idx).into(),
                space.into(),
                Option::<Uuid>::None.into(),
                person.into(),
                "request".into(),
                "person".into(),
                req.into(),
                task,
                actor.into(),
                false.into(),
                refs.now.into(),
            ]),
        label,
    )
    .await;
}

async fn verify_agent_arrival_nonexistent_tenant(fixture: &Fixture, refs: &MkrRefs) {
    exec_fk_error(
        fixture,
        Query::insert()
            .into_table(AgentArrival::Table)
            .columns([
                AgentArrival::Id,
                AgentArrival::TenantId,
                AgentArrival::Seq,
                AgentArrival::AgentId,
                AgentArrival::Kind,
                AgentArrival::Route,
                AgentArrival::Acknowledged,
                AgentArrival::CreatedAt,
            ])
            .values_panic([
                Uuid::now_v7().into(),
                Uuid::now_v7().into(),
                9007_i64.into(),
                Uuid::now_v7().into(),
                "answer".into(),
                "agent".into(),
                false.into(),
                refs.now.into(),
            ]),
        "arrival insert nonexistent tenant_id",
    )
    .await;
}

async fn verify_task_delete_no_action(fixture: &Fixture, refs: &MkrRefs) {
    fixture
        .database
        .execute(
            Query::delete()
                .from_table(AgentArrival::Table)
                .and_where(Expr::col(AgentArrival::TaskId).eq(refs.task_a_del.clone())),
        )
        .await
        .unwrap();
    exec_fk_error(
        fixture,
        Query::delete()
            .from_table(SpaceTask::Table)
            .and_where(Expr::col(SpaceTask::Id).eq(refs.task_a_del.clone())),
        "space_task raw delete refused by space_person_request NO ACTION",
    )
    .await;
}

async fn verify_goal_change_version_links(fixture: &Fixture, refs: &TaskFileRefs) {
    let input = serde_json::from_value(
        json!({"version":1,"title":"Proposed launch","rationale":"Clarify the scope"}),
    )
    .unwrap();
    let goal = fixture
        .state
        .run_write(async |write| {
            lorebay_core::propose_goal_change(
                write,
                &fixture.agent,
                lorebay_core::PursuitTarget {
                    path_space: Some(SPACE),
                    goal_id: &refs.goal_a.to_string(),
                },
                input,
            )
            .await
        })
        .await
        .unwrap();
    let request = goal
        .waiting
        .iter()
        .map(RequestReadExt::expect_full)
        .find(|r| r.kind == "proposal")
        .unwrap()
        .request
        .id;
    for (column, value) in [
        (SpaceGoalProposalVersion::AuthorPersonId, refs.person_b),
        (SpaceGoalProposalVersion::TenantId, refs.tenant_b),
    ] {
        exec_fk_error(
            fixture,
            Query::update()
                .table(SpaceGoalProposalVersion::Table)
                .value(column, value)
                .and_where(Expr::col(SpaceGoalProposalVersion::RequestId).eq(request)),
            "space_goal_proposal_version cross-tenant link",
        )
        .await;
    }
}
