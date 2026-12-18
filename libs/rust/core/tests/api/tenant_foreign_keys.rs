use std::env;
use std::fmt::Debug;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_core::{
    Caller, CreatedTask, DecisionInput, DeclineTaskInput, FileAt, LinkAddress, LinkText,
    NewAgentFileLink, NewSpace, OpenNoteInput, OpenNoteKind, StorePart, TaskChanges,
    TaskDeclineReason, TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, TaskState,
    TaskTarget, VerifiedAgentOutcome, VerifiedItemInput, VerifyTaskInput, change_task,
    create_space, decline_task, delete_task, finish_task, link_agent_file, plan_task,
    put_agent_file_part, read_space, read_task, verify_task,
};
use sea_orm::sea_query::{Expr, ExprTrait, Query, SimpleExpr};
use sea_orm::{ConnectionTrait, DbErr, DeriveIden, SqlErr, StatementBuilder};
use uuid::Uuid;

use super::agent_file_stores::support::body as store_body;
use super::helpers::{
    Fixture, SPACE, append, complete, new_task, register, target, title, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;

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
    Id,
    LinkAddress,
    Number,
    Received,
    RecordedForPersonId,
    Scanned,
    SpaceId,
    Summary,
    Table,
    TaskId,
    TenantId,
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
    Holder,
    Id,
    LastActivityAt,
    LastHolderWriteAt,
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

#[derive(DeriveIden)]
enum SpaceTaskResult {
    AgentId,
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

struct Tenants {
    now: DateTime<FixedOffset>,
    space_a: Uuid,
    space_b: Uuid,
    tenant_a: Uuid,
    tenant_b: Uuid,
}

struct TaskFileRefs {
    agent_a: Uuid,
    cp_a: Uuid,
    cp_b: Uuid,
    file_a: Uuid,
    file_b: Uuid,
    file_cascade: Uuid,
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
    TaskFileRefs {
        agent_a: fixture.agent.agent.as_ref().unwrap().id.parse().unwrap(),
        cp_a,
        cp_b,
        file_a: file_a.parse().unwrap(),
        file_b: file_b.parse().unwrap(),
        file_cascade,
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
                file: &uploaded.id,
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
    uploaded.id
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
    for (label, column, value, number) in [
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
    ] {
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
}

type TaskInsertCase = (
    &'static str,
    (Uuid, Uuid, Uuid),
    (
        Option<Uuid>,
        Option<Uuid>,
        Option<SimpleExpr>,
        Option<SimpleExpr>,
    ),
    i64,
);

fn task_insert_cases(refs: &TaskFileRefs) -> [TaskInsertCase; 8] {
    let task_b = task_id_expr(refs.space_b, 1);
    let task_a2 = task_id_expr(refs.space_a2, 1);
    [
        (
            "space_task cross-tenant space_id insert",
            (refs.tenant_a, refs.space_b, refs.person_a),
            (None, None, None, None),
            101,
        ),
        (
            "space_task cross-tenant person_id insert",
            (refs.tenant_a, refs.space_a, refs.person_b),
            (None, None, None, None),
            102,
        ),
        (
            "space_task cross-tenant planner_person_id insert",
            (refs.tenant_a, refs.space_a, refs.person_a),
            (Some(refs.person_b), None, None, None),
            103,
        ),
        (
            "space_task cross-tenant state_changed_by insert",
            (refs.tenant_a, refs.space_a, refs.person_a),
            (None, Some(refs.person_b), None, None),
            104,
        ),
        (
            "space_task cross-tenant parent_id insert",
            (refs.tenant_a, refs.space_a, refs.person_a),
            (None, None, Some(task_b.clone()), None),
            105,
        ),
        (
            "space_task same-tenant cross-space parent_id insert",
            (refs.tenant_a, refs.space_a, refs.person_a),
            (None, None, Some(task_a2.clone()), None),
            106,
        ),
        (
            "space_task cross-tenant cancel_of insert",
            (refs.tenant_a, refs.space_a, refs.person_a),
            (None, None, None, Some(task_b)),
            107,
        ),
        (
            "space_task same-tenant cross-space cancel_of insert",
            (refs.tenant_a, refs.space_a, refs.person_a),
            (None, None, None, Some(task_a2)),
            109,
        ),
    ]
}

async fn verify_task_inserts(fixture: &Fixture, refs: &TaskFileRefs) {
    let task_a = task_id_expr(refs.space_a, 1);
    insert_task_row(
        fixture,
        refs,
        (refs.tenant_a, refs.space_a, refs.person_a),
        (None, None, Some(task_a.clone()), None),
        100,
    )
    .await
    .unwrap();
    insert_task_row(
        fixture,
        refs,
        (refs.tenant_a, refs.space_a, refs.person_a),
        (None, None, None, Some(task_a)),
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
    for (label, tenant_id, task_id, person_id) in [
        (
            "space_task_result cross-tenant task_id insert",
            refs.tenant_a,
            task_b,
            refs.person_a,
        ),
        (
            "space_task_result cross-tenant person_id insert",
            refs.tenant_a,
            task_a,
            refs.person_b,
        ),
    ] {
        exec_fk_error(
            fixture,
            Query::insert()
                .into_table(SpaceTaskResult::Table)
                .columns([
                    SpaceTaskResult::Id,
                    SpaceTaskResult::TenantId,
                    SpaceTaskResult::TaskId,
                    SpaceTaskResult::Version,
                    SpaceTaskResult::Headline,
                    SpaceTaskResult::PersonId,
                    SpaceTaskResult::AgentId,
                    SpaceTaskResult::NoReviewerYet,
                    SpaceTaskResult::CreatedAt,
                    SpaceTaskResult::UpdatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    tenant_id.into(),
                    task_id,
                    99_i64.into(),
                    "Cross".into(),
                    person_id.into(),
                    refs.agent_a.into(),
                    false.into(),
                    refs.now.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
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
                    SpaceTaskResultDeliverable::CreatedAt,
                ])
                .values_panic([
                    Uuid::now_v7().into(),
                    refs.tenant_a.into(),
                    result_id,
                    99_i64.into(),
                    file_id.into(),
                    99_i64.into(),
                    refs.now.into(),
                ]),
            label,
        )
        .await;
    }
}

async fn insert_task_row(
    fixture: &Fixture,
    refs: &TaskFileRefs,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    (planner_person_id, state_changed_by, parent_id, cancel_of): (
        Option<Uuid>,
        Option<Uuid>,
        Option<SimpleExpr>,
        Option<SimpleExpr>,
    ),
    number: i64,
) -> Result<sea_orm::ExecResult, DbErr> {
    const COLUMNS: [SpaceTask; 27] = [
        SpaceTask::Id,
        SpaceTask::TenantId,
        SpaceTask::SpaceId,
        SpaceTask::Number,
        SpaceTask::RandomId,
        SpaceTask::PersonId,
        SpaceTask::AgentId,
        SpaceTask::Holder,
        SpaceTask::LastHolderWriteAt,
        SpaceTask::Quiet,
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
        (planner_person_id, state_changed_by, parent_id, cancel_of),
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
    (planner_person_id, state_changed_by, parent_id, cancel_of): (
        Option<Uuid>,
        Option<Uuid>,
        Option<SimpleExpr>,
        Option<SimpleExpr>,
    ),
    number: i64,
) -> [SimpleExpr; 27] {
    let is_cancel = cancel_of.is_some();
    [
        Uuid::now_v7().into(),
        tenant_id.into(),
        space_id.into(),
        number.into(),
        Uuid::now_v7().into(),
        person_id.into(),
        refs.agent_a.into(),
        (!is_cancel).then_some(refs.agent_a).into(),
        refs.now.into(),
        false.into(),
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
                    SpaceAgentFile::Summary,
                    SpaceAgentFile::CreatedAt,
                    SpaceAgentFile::CompletedAt,
                    SpaceAgentFile::Scanned,
                    SpaceAgentFile::Received,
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
                    "Link".into(),
                    refs.now.into(),
                    refs.now.into(),
                    false.into(),
                    0_i64.into(),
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
