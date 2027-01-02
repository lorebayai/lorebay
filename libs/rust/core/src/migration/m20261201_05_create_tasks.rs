use lorebay_types::{INDEXED_LINE_CEILING, LINE_CEILING, LINK_CEILING, TEXT_CEILING};
use sea_orm_migration::prelude::Table as TableBuilder;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, integer, json_binary_null, text, text_null, text_uniq,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null, uuid_uniq,
};

use super::identifiers::*;
use super::{byte_length, composite_fk, index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(task()).await?;
        manager.create_table(task_blocker()).await?;
        manager.create_table(task_goal_history()).await?;
        manager.create_table(checkpoint()).await?;
        manager.create_table(task_result()).await?;
        manager.create_table(task_verdict()).await?;
        manager.create_table(task_verified_item()).await?;
        manager.create_table(task_verified_outcome()).await?;
        manager.create_table(task_result_decision()).await?;
        manager.create_table(task_result_open_note()).await?;
        manager.create_table(goal_plan()).await?;
        manager.create_table(goal_plan_milestone()).await?;
        manager.create_table(goal_plan_milestone_check()).await?;
        manager.create_table(goal_plan_item()).await?;
        manager.create_table(goal_plan_item_check()).await?;
        manager.create_table(goal_plan_drop()).await?;
        task_indexes(manager).await?;
        task_verdict_indexes(manager).await?;
        manager.create_index(task_blocker_index()).await?;
        manager.create_index(task_goal_history_index()).await?;
        result_section_indexes(manager).await?;
        goal_plan_indexes(manager).await?;
        create_member_suggestions(manager).await?;
        Ok(())
    }
}

async fn task_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for definition in [
        index(
            "space_task_state_claim_lapses_at_idx",
            SpaceTask::Table,
            [SpaceTask::State, SpaceTask::ClaimLapsesAt],
        ),
        index(
            "space_task_parent_id_space_id_idx",
            SpaceTask::Table,
            [SpaceTask::ParentId, SpaceTask::SpaceId],
        ),
        index(
            "space_task_goal_id_state_idx",
            SpaceTask::Table,
            [SpaceTask::GoalId, SpaceTask::State],
        ),
        index(
            "space_task_cancel_of_space_id_idx",
            SpaceTask::Table,
            [SpaceTask::CancelOf, SpaceTask::SpaceId],
        ),
        task_deletion_link_index("space_task_tenant_space_parent_idx", SpaceTask::ParentId),
        task_deletion_link_index("space_task_tenant_space_cancel_of_idx", SpaceTask::CancelOf),
        index(
            "space_task_space_activity",
            SpaceTask::Table,
            [SpaceTask::SpaceId, SpaceTask::LastActivityAt],
        ),
        index(
            "space_task_space_person",
            SpaceTask::Table,
            [SpaceTask::SpaceId, SpaceTask::PersonId, SpaceTask::State],
        ),
        index(
            "space_checkpoint_tenant_task",
            SpaceCheckpoint::Table,
            [SpaceCheckpoint::TenantId, SpaceCheckpoint::TaskId],
        ),
        index(
            "space_checkpoint_task_time",
            SpaceCheckpoint::Table,
            [SpaceCheckpoint::TaskId, SpaceCheckpoint::CreatedAt],
        ),
        index(
            "space_checkpoint_task_chapter",
            SpaceCheckpoint::Table,
            [SpaceCheckpoint::TaskId, SpaceCheckpoint::Chapter],
        )
        .unique()
        .to_owned(),
    ] {
        manager.create_index(definition).await?;
    }
    Ok(())
}

fn task_deletion_link_index(name: &str, link: SpaceTask) -> IndexCreateStatement {
    let mut definition = index(
        name,
        SpaceTask::Table,
        [SpaceTask::TenantId, SpaceTask::SpaceId, link],
    );
    definition.cond_where(Expr::col(link).is_not_null());
    definition
}

async fn task_verdict_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for definition in [
        index(
            "space_task_verdict_decline_of_task_id_space_id_idx",
            SpaceTaskVerdict::Table,
            [SpaceTaskVerdict::DeclineOfTaskId, SpaceTaskVerdict::SpaceId],
        ),
        index(
            "space_task_verdict_tenant_id_space_id_verdict_created_at_idx",
            SpaceTaskVerdict::Table,
            [
                SpaceTaskVerdict::TenantId,
                SpaceTaskVerdict::SpaceId,
                SpaceTaskVerdict::Verdict,
                SpaceTaskVerdict::CreatedAt,
            ],
        ),
    ] {
        manager.create_index(definition).await?;
    }
    Ok(())
}

async fn result_section_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let mut task_version = index(
        "space_task_result_task_version",
        SpaceTaskResult::Table,
        [SpaceTaskResult::TaskId, SpaceTaskResult::Version],
    );
    task_version
        .unique()
        .cond_where(Expr::col(SpaceTaskResult::CheckpointId).is_null());
    let mut checkpoint = index(
        "space_task_result_checkpoint_id_key",
        SpaceTaskResult::Table,
        [SpaceTaskResult::CheckpointId],
    );
    checkpoint.unique();
    for definition in [
        task_version,
        checkpoint,
        index(
            "space_task_result_task_id_idx",
            SpaceTaskResult::Table,
            [SpaceTaskResult::TaskId],
        ),
        index(
            "space_task_result_tenant_id_review_state_review_changed_at_idx",
            SpaceTaskResult::Table,
            [
                SpaceTaskResult::TenantId,
                SpaceTaskResult::ReviewState,
                SpaceTaskResult::ReviewChangedAt,
            ],
        ),
        index(
            "space_task_verified_item_checkpoint_id_idx",
            SpaceTaskVerifiedItem::Table,
            [SpaceTaskVerifiedItem::CheckpointId],
        ),
        index(
            "space_task_result_decision_checkpoint_id_idx",
            SpaceTaskResultDecision::Table,
            [SpaceTaskResultDecision::CheckpointId],
        ),
        index(
            "space_task_result_open_note_checkpoint_id_idx",
            SpaceTaskResultOpenNote::Table,
            [SpaceTaskResultOpenNote::CheckpointId],
        ),
    ] {
        manager.create_index(definition).await?;
    }
    Ok(())
}

fn task() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTask::Table)
        .col(uuid(SpaceTask::Id).primary_key())
        .col(uuid(SpaceTask::TenantId))
        .col(uuid(SpaceTask::SpaceId))
        .col(big_integer(SpaceTask::Number))
        .col(text_uniq(SpaceTask::LinkToken))
        .col(uuid_uniq(SpaceTask::RandomId))
        .col(uuid(SpaceTask::PersonId))
        .col(uuid_null(SpaceTask::AgentId))
        .col(uuid_null(SpaceTask::Holder))
        .col(uuid_null(SpaceTask::HoldingSignInId))
        .col(text_null(SpaceTask::HoldingSessionKey))
        .col(timestamp_with_time_zone_null(SpaceTask::ClaimedAt))
        .col(timestamp_with_time_zone_null(SpaceTask::ClaimLapsesAt))
        .col(timestamp_with_time_zone_null(
            SpaceTask::ClaimLeaseStartedAt,
        ))
        .col(timestamp_with_time_zone_null(SpaceTask::ClaimLapsedAt))
        .col(uuid_null(SpaceTask::LapsedHolder))
        .col(timestamp_with_time_zone(SpaceTask::LastHolderWriteAt))
        .col(boolean(SpaceTask::Quiet).default(false))
        .col(uuid_null(SpaceTask::GoalId))
        .col(uuid_null(SpaceTask::ParentId))
        .col(uuid_null(SpaceTask::PlannerPersonId))
        .col(uuid_null(SpaceTask::PlannerAgentId))
        .col(text_null(SpaceTask::StateReason))
        .col(text_null(SpaceTask::StateReasonCode))
        .col(json_binary_null(SpaceTask::StateReasonValues))
        .col(json_binary_null(SpaceTask::BlockersRemoved))
        .col(uuid_null(SpaceTask::StateChangedBy))
        .col(uuid_null(SpaceTask::StateChangedAgentId))
        .col(timestamp_with_time_zone(SpaceTask::StateChangedAt))
        .col(timestamp_with_time_zone(SpaceTask::CreatedAt))
        .col(text(SpaceTask::Title))
        .col(uuid_null(SpaceTask::TitlePersonId))
        .col(uuid_null(SpaceTask::TitleAgentId))
        .col(text(SpaceTask::TextFolded).default(""))
        .col(text_null(SpaceTask::Brief))
        .col(text(SpaceTask::State))
        .col(big_integer(SpaceTask::ResultVersion).default(0))
        .col(timestamp_with_time_zone_null(SpaceTask::StartedAt))
        .col(timestamp_with_time_zone_null(SpaceTask::EndedAt))
        .col(timestamp_with_time_zone(SpaceTask::LastActivityAt))
        // Denormalize checkpoint summaries so task lists avoid one query per row.
        .col(text_null(SpaceTask::LatestCheckpointHeadline))
        .col(timestamp_with_time_zone_null(SpaceTask::LatestCheckpointAt))
        .col(big_integer(SpaceTask::CheckpointCount).default(0))
        .to_owned();
    task_keys(&mut table);
    task_ending_columns(&mut table);
    task_checks(&mut table);
    task_reason_checks(&mut table);
    task_ending_checks(&mut table);
    task_ending_state_checks(&mut table);
    task_holding_session_checks(&mut table);
    task_brief_check(&mut table);
    table
}

fn task_brief_check(table: &mut TableCreateStatement) {
    table.check((
        "space_task_brief_check",
        Expr::col(SpaceTask::Brief)
            .is_null()
            .or(length(SpaceTask::Brief).between(1, TEXT_CEILING)),
    ));
}

fn task_blocker() -> TableCreateStatement {
    use SpaceTaskBlocker as B;
    Table::create()
        .table(B::Table)
        .col(uuid(B::TenantId))
        .col(uuid(B::SpaceId))
        .col(uuid(B::TaskId))
        .col(uuid(B::BlockedById))
        .col(timestamp_with_time_zone(B::CreatedAt))
        .primary_key(
            Index::create()
                .name("space_task_blocker_pkey")
                .col(B::TenantId)
                .col(B::TaskId)
                .col(B::BlockedById),
        )
        .check((
            "space_task_blocker_blocked_by_id_check",
            Expr::col(B::TaskId).ne(Expr::col(B::BlockedById)),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_blocker_tenant_id_space_id_task_id_fkey",
            B::Table,
            (B::TenantId, B::SpaceId, B::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_blocker_tenant_id_space_id_blocked_by_id_fkey",
            B::Table,
            (B::TenantId, B::SpaceId, B::BlockedById),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .to_owned()
}

fn task_blocker_index() -> IndexCreateStatement {
    use SpaceTaskBlocker as B;
    index(
        "space_task_blocker_tenant_id_blocked_by_id_idx",
        B::Table,
        [B::TenantId, B::BlockedById],
    )
}

fn task_goal_history() -> TableCreateStatement {
    use SpaceTaskGoalHistory as H;
    Table::create()
        .table(H::Table)
        .col(uuid(H::Id).primary_key())
        .col(uuid(H::TenantId))
        .col(uuid(H::SpaceId))
        .col(uuid(H::TaskId))
        .col(uuid_null(H::GoalId))
        .col(text(H::State))
        .col(timestamp_with_time_zone(H::ChangedAt))
        .col(timestamp_with_time_zone(H::CreatedAt))
        .col(timestamp_with_time_zone(H::UpdatedAt))
        .check((
            "space_task_goal_history_state_check",
            Expr::col(H::State).is_in(["open", "done", "failed", "canceled"]),
        ))
        .index(
            Index::create()
                .name("space_task_goal_history_tenant_id_task_id_changed_at_key")
                .unique()
                .col(H::TenantId)
                .col(H::TaskId)
                .col(H::ChangedAt),
        )
        .foreign_key(&mut composite_fk(
            "space_task_goal_history_tenant_id_space_id_task_id_fkey",
            H::Table,
            (H::TenantId, H::SpaceId, H::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_goal_history_tenant_id_space_id_goal_id_fkey",
            H::Table,
            (H::TenantId, H::SpaceId, H::GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .to_owned()
}

fn task_goal_history_index() -> IndexCreateStatement {
    use SpaceTaskGoalHistory as H;
    index(
        "space_task_goal_history_tenant_id_goal_id_changed_at_idx",
        H::Table,
        [H::TenantId, H::GoalId, H::ChangedAt],
    )
}

fn task_keys(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("space_task_space_number")
                .unique()
                .col(SpaceTask::SpaceId)
                .col(SpaceTask::Number),
        )
        .index(
            Index::create()
                .name("space_task_tenant_id_id_key")
                .unique()
                .col(SpaceTask::TenantId)
                .col(SpaceTask::Id),
        )
        .index(
            Index::create()
                .name("space_task_tenant_id_space_id_id_key")
                .unique()
                .col(SpaceTask::TenantId)
                .col(SpaceTask::SpaceId)
                .col(SpaceTask::Id),
        );
    task_foreign_keys(table);
}

fn task_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_space_id_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_person_id_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_planner_person_id_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::PlannerPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_state_changed_by_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::StateChangedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_title_person_id_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::TitlePersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_space_id_parent_id_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::ParentId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_space_id_goal_id_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ));
}

fn task_holding_session_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_holding_session_key_check",
            Expr::col(SpaceTask::HoldingSessionKey)
                .is_null()
                .or(length(SpaceTask::HoldingSessionKey).lte(256)),
        ))
        .check((
            "space_task_holding_session_pair_check",
            Expr::col(SpaceTask::HoldingSignInId)
                .is_null()
                .eq(Expr::col(SpaceTask::HoldingSessionKey).is_null()),
        ))
        .check((
            "space_task_holding_session_holder_check",
            Expr::col(SpaceTask::HoldingSignInId)
                .is_null()
                .or(Expr::col(SpaceTask::Holder).is_not_null()),
        ));
}

fn task_ending_columns(table: &mut TableCreateStatement) {
    table
        .col(text_null(SpaceTask::ResultHeadline))
        .col(big_integer(SpaceTask::ResultRevision).default(0))
        .col(timestamp_with_time_zone_null(SpaceTask::ResultChangedAt))
        .col(text_null(SpaceTask::FailureTried))
        .col(text_null(SpaceTask::FailureNeeds))
        .col(text_null(SpaceTask::FailureNext))
        .col(text_null(SpaceTask::SideEffects))
        .col(timestamp_with_time_zone_null(SpaceTask::SponsorOpenedAt))
        .col(text_null(SpaceTask::CancelCode))
        .col(text_null(SpaceTask::CancelWords))
        .col(uuid_null(SpaceTask::CancelOf))
        .foreign_key(&mut composite_fk(
            "space_task_tenant_id_space_id_cancel_of_fkey",
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::CancelOf),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ));
}

fn task_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_claim_lease_check",
            Expr::col(SpaceTask::ClaimLapsesAt)
                .is_null()
                .eq(Expr::col(SpaceTask::ClaimLeaseStartedAt).is_null()),
        ))
        .check((
            "space_task_title_check",
            length(SpaceTask::Title).between(1, LINE_CEILING),
        ))
        .check((
            "space_task_state_reason_check",
            Expr::col(SpaceTask::StateReason)
                .is_null()
                .or(length(SpaceTask::StateReason).between(1, TEXT_CEILING)),
        ))
        .check(Expr::col(SpaceTask::State).is_in([
            "planned", "working", "waiting", "done", "failed", "canceled",
        ]))
        .check(
            Expr::col(SpaceTask::State)
                .is_in(["working", "waiting"])
                .eq(Expr::col(SpaceTask::Holder).is_not_null()),
        )
        .check(
            Expr::col(SpaceTask::State)
                .is_in(["done", "failed", "canceled"])
                .eq(Expr::col(SpaceTask::EndedAt).is_not_null()),
        )
        .check(
            Expr::col(SpaceTask::State)
                .eq("planned")
                .or(Expr::col(SpaceTask::State)
                    .is_in(["failed", "canceled"])
                    .eq(Expr::col(SpaceTask::StateReason)
                        .is_not_null()
                        .or(Expr::col(SpaceTask::StateReasonCode).is_not_null()))),
        )
        .check((
            "space_task_link_token_check",
            length(SpaceTask::LinkToken).eq(8),
        ));
    task_checkpoint_checks(table);
}

fn task_checkpoint_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_latest_checkpoint_headline_check",
            Expr::col(SpaceTask::LatestCheckpointHeadline)
                .is_null()
                .or(length(SpaceTask::LatestCheckpointHeadline).between(1, LINE_CEILING)),
        ))
        .check((
            "space_task_checkpoint_count_check",
            Expr::col(SpaceTask::CheckpointCount).gte(0),
        ))
        .check(
            Expr::col(SpaceTask::CheckpointCount)
                .eq(0)
                .eq(Expr::col(SpaceTask::LatestCheckpointAt).is_null()),
        )
        .check(
            Expr::col(SpaceTask::LatestCheckpointHeadline)
                .is_null()
                .eq(Expr::col(SpaceTask::LatestCheckpointAt).is_null()),
        );
}

fn task_ending_checks(table: &mut TableCreateStatement) {
    for (name, column) in [
        ("space_task_failure_tried_check", SpaceTask::FailureTried),
        ("space_task_failure_needs_check", SpaceTask::FailureNeeds),
        ("space_task_failure_next_check", SpaceTask::FailureNext),
        ("space_task_side_effects_check", SpaceTask::SideEffects),
    ] {
        table.check((
            name,
            Expr::col(column)
                .is_null()
                .or(length(column).between(1, TEXT_CEILING)),
        ));
    }
    table
        .check((
            "space_task_result_headline_check",
            Expr::col(SpaceTask::ResultHeadline)
                .is_null()
                .or(length(SpaceTask::ResultHeadline).between(1, LINE_CEILING)),
        ))
        .check((
            "space_task_result_revision_check",
            Expr::col(SpaceTask::ResultRevision).gte(0),
        ))
        .check((
            "space_task_cancel_code_check",
            Expr::col(SpaceTask::CancelCode)
                .is_null()
                .or(Expr::col(SpaceTask::CancelCode).is_in([
                    "duplicate",
                    "not_needed",
                    "stopped",
                    "wont_do",
                ])),
        ))
        .check((
            "space_task_cancel_words_check",
            Expr::col(SpaceTask::CancelWords)
                .is_null()
                .or(length(SpaceTask::CancelWords).between(1, TEXT_CEILING)),
        ));
}

fn task_ending_state_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_done_result_headline_check",
            Expr::col(SpaceTask::State)
                .ne("done")
                .or(Expr::col(SpaceTask::ResultHeadline).is_not_null()),
        ))
        .check((
            "space_task_failure_columns_check",
            Cond::any()
                .add(Expr::col(SpaceTask::State).eq("failed"))
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTask::FailureTried).is_null())
                        .add(Expr::col(SpaceTask::FailureNeeds).is_null())
                        .add(Expr::col(SpaceTask::FailureNext).is_null()),
                ),
        ))
        .check((
            "space_task_cancel_columns_check",
            Cond::any()
                .add(Expr::col(SpaceTask::State).eq("canceled"))
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTask::CancelCode).is_null())
                        .add(Expr::col(SpaceTask::CancelWords).is_null())
                        .add(Expr::col(SpaceTask::CancelOf).is_null())
                        .add(Expr::col(SpaceTask::SideEffects).is_null()),
                ),
        ))
        .check((
            "space_task_cancel_of_check",
            Cond::any()
                .add(Expr::col(SpaceTask::CancelOf).is_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTask::CancelCode).is_not_null())
                        .add(Expr::col(SpaceTask::CancelCode).eq("duplicate")),
                ),
        ))
        .check((
            "space_task_cancel_code_words_check",
            Expr::col(SpaceTask::CancelCode)
                .is_null()
                .eq(Expr::col(SpaceTask::CancelWords).is_null()),
        ));
}

fn task_result() -> TableCreateStatement {
    let mut statement = Table::create();
    statement
        .table(SpaceTaskResult::Table)
        .col(uuid(SpaceTaskResult::Id).primary_key())
        .col(uuid(SpaceTaskResult::TenantId))
        .col(uuid(SpaceTaskResult::TaskId))
        .col(big_integer(SpaceTaskResult::Version))
        .check((
            "space_task_result_version_check",
            Expr::col(SpaceTaskResult::Version).gte(0),
        ))
        .col(text_null(SpaceTaskResult::Headline))
        .check((
            "space_task_result_headline_check",
            Expr::col(SpaceTaskResult::Headline)
                .is_null()
                .or(length(SpaceTaskResult::Headline).between(1, LINE_CEILING)),
        ))
        .check((
            "space_task_result_done_headline_check",
            Expr::col(SpaceTaskResult::Version)
                .eq(0)
                .or(Expr::col(SpaceTaskResult::Headline).is_not_null()),
        ))
        .col(text_null(SpaceTaskResult::TextFolded))
        .col(text_null(SpaceTaskResult::Next))
        .check((
            "space_task_result_next_check",
            Expr::col(SpaceTaskResult::Next)
                .is_null()
                .or(length(SpaceTaskResult::Next).between(1, TEXT_CEILING)),
        ));
    add_task_result_confidence_and_meta(&mut statement);
    statement
}

fn add_task_result_confidence_and_meta(statement: &mut TableCreateStatement) {
    statement
        .col(text_null(SpaceTaskResult::ConfidenceLevel))
        .check((
            "space_task_result_confidence_level_check",
            Expr::col(SpaceTaskResult::ConfidenceLevel)
                .is_null()
                .or(Expr::col(SpaceTaskResult::ConfidenceLevel).is_in(["high", "medium", "low"])),
        ))
        .col(text_null(SpaceTaskResult::ConfidenceReason))
        .check((
            "space_task_result_confidence_reason_check",
            Expr::col(SpaceTaskResult::ConfidenceReason)
                .is_null()
                .or(length(SpaceTaskResult::ConfidenceReason).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_task_result_confidence_pair_check",
            Expr::col(SpaceTaskResult::ConfidenceLevel)
                .is_null()
                .eq(Expr::col(SpaceTaskResult::ConfidenceReason).is_null()),
        ))
        .col(uuid(SpaceTaskResult::PersonId))
        .col(uuid(SpaceTaskResult::AgentId))
        .col(boolean(SpaceTaskResult::NoReviewerYet).default(false))
        .col(text(SpaceTaskResult::ReviewState).default("unreviewed"))
        .check((
            "space_task_result_review_state_check",
            Expr::col(SpaceTaskResult::ReviewState).is_in([
                "unreviewed",
                "accepted",
                "changes_requested",
                "declined",
            ]),
        ))
        .col(timestamp_with_time_zone_null(
            SpaceTaskResult::ReviewChangedAt,
        ))
        .check((
            "space_task_result_review_changed_at_check",
            Expr::col(SpaceTaskResult::ReviewState)
                .eq("unreviewed")
                .eq(Expr::col(SpaceTaskResult::ReviewChangedAt).is_null()),
        ))
        .col(uuid_null(SpaceTaskResult::UsedByAgentId))
        .col(timestamp_with_time_zone_null(SpaceTaskResult::UsedAt))
        .check((
            "space_task_result_used_check",
            Expr::col(SpaceTaskResult::UsedByAgentId)
                .is_null()
                .eq(Expr::col(SpaceTaskResult::UsedAt).is_null()),
        ));
    add_task_result_checkpoint_and_times(statement);
    task_result_keys(statement);
}

fn add_task_result_checkpoint_and_times(statement: &mut TableCreateStatement) {
    statement
        .col(uuid_null(SpaceTaskResult::CheckpointId))
        .check((
            "space_task_result_checkpoint_version_check",
            Expr::col(SpaceTaskResult::CheckpointId)
                .is_null()
                .or(Expr::col(SpaceTaskResult::Version).eq(0)),
        ))
        .col(timestamp_with_time_zone(SpaceTaskResult::CreatedAt))
        .col(timestamp_with_time_zone(SpaceTaskResult::UpdatedAt));
}

fn task_result_keys(statement: &mut TableCreateStatement) {
    statement
        .index(
            Index::create()
                .name("space_task_result_tenant_id_id_key")
                .unique()
                .col(SpaceTaskResult::TenantId)
                .col(SpaceTaskResult::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_task_result_tenant_id_task_id_fkey",
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_result_tenant_id_person_id_fkey",
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_result_tenant_id_checkpoint_id_fkey",
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::CheckpointId),
            SpaceCheckpoint::Table,
            (SpaceCheckpoint::TenantId, SpaceCheckpoint::Id),
        ));
}

fn task_verdict() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTaskVerdict::Table)
        .col(uuid(SpaceTaskVerdict::Id).primary_key())
        .col(uuid(SpaceTaskVerdict::TenantId))
        .col(uuid(SpaceTaskVerdict::SpaceId))
        .col(uuid(SpaceTaskVerdict::TaskResultId))
        .col(big_integer(SpaceTaskVerdict::Sequence))
        .check((
            "space_task_verdict_sequence_check",
            Expr::col(SpaceTaskVerdict::Sequence).gte(1),
        ))
        .col(text(SpaceTaskVerdict::Verdict))
        .check((
            "space_task_verdict_verdict_check",
            Expr::col(SpaceTaskVerdict::Verdict).is_in([
                "accepted",
                "changes_requested",
                "declined",
            ]),
        ))
        .col(uuid(SpaceTaskVerdict::DecidedBy))
        .col(text(SpaceTaskVerdict::DecidedChannel))
        .check((
            "space_task_verdict_decided_channel_check",
            Expr::col(SpaceTaskVerdict::DecidedChannel).is_in(["web", "cli", "cli_token", "relay"]),
        ))
        .col(text_null(SpaceTaskVerdict::DecidedDevice))
        .check((
            "space_task_verdict_decided_device_check",
            Expr::col(SpaceTaskVerdict::DecidedDevice)
                .is_null()
                .or(length(SpaceTaskVerdict::DecidedDevice).between(1, INDEXED_LINE_CEILING)),
        ))
        .col(boolean(SpaceTaskVerdict::OwnParty).default(false))
        .check((
            "space_task_verdict_own_party_check",
            Expr::col(SpaceTaskVerdict::OwnParty)
                .eq(false)
                .or(Expr::col(SpaceTaskVerdict::Verdict).eq("accepted")),
        ))
        .col(text_null(SpaceTaskVerdict::Reason))
        .col(text_null(SpaceTaskVerdict::ReturnTag))
        .col(text_null(SpaceTaskVerdict::DeclineReason))
        .col(uuid_null(SpaceTaskVerdict::DeclineOfTaskId))
        .col(timestamp_with_time_zone(SpaceTaskVerdict::CreatedAt))
        .col(timestamp_with_time_zone(SpaceTaskVerdict::UpdatedAt))
        .index(
            Index::create()
                .name("space_task_verdict_task_result_id_sequence_key")
                .unique()
                .col(SpaceTaskVerdict::TaskResultId)
                .col(SpaceTaskVerdict::Sequence),
        )
        .to_owned();
    task_verdict_checks(&mut table);
    task_verdict_foreign_keys(&mut table);
    table
}

fn task_verdict_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_verdict_reason_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTaskVerdict::Verdict).eq("changes_requested"))
                        .add(Expr::col(SpaceTaskVerdict::Reason).is_not_null())
                        .add(length(SpaceTaskVerdict::Reason).between(1, TEXT_CEILING)),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTaskVerdict::Verdict).ne("changes_requested"))
                        .add(Expr::col(SpaceTaskVerdict::Reason).is_null()),
                ),
        ))
        .check((
            "space_task_verdict_return_tag_check",
            Expr::col(SpaceTaskVerdict::ReturnTag)
                .is_null()
                .or(Expr::col(SpaceTaskVerdict::Verdict)
                    .eq("changes_requested")
                    .and(Expr::col(SpaceTaskVerdict::ReturnTag).is_in([
                        "incomplete",
                        "needs_evidence",
                        "has_errors",
                    ]))),
        ))
        .check((
            "space_task_verdict_decline_reason_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTaskVerdict::Verdict).eq("declined"))
                        .add(Expr::col(SpaceTaskVerdict::DeclineReason).is_in([
                            "duplicate",
                            "not_needed",
                            "wrong_approach",
                        ])),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTaskVerdict::Verdict).ne("declined"))
                        .add(Expr::col(SpaceTaskVerdict::DeclineReason).is_null()),
                ),
        ))
        .check((
            "space_task_verdict_decline_of_task_id_check",
            Expr::col(SpaceTaskVerdict::DeclineOfTaskId)
                .is_null()
                .or(Expr::col(SpaceTaskVerdict::DeclineReason).eq("duplicate")),
        ));
}

fn task_verdict_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_task_verdict_tenant_id_space_id_fkey",
            SpaceTaskVerdict::Table,
            (SpaceTaskVerdict::TenantId, SpaceTaskVerdict::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_verdict_tenant_id_task_result_id_fkey",
            SpaceTaskVerdict::Table,
            (SpaceTaskVerdict::TenantId, SpaceTaskVerdict::TaskResultId),
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_verdict_tenant_id_decided_by_fkey",
            SpaceTaskVerdict::Table,
            (SpaceTaskVerdict::TenantId, SpaceTaskVerdict::DecidedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_verdict_tenant_id_space_id_decline_of_task_id_fkey",
            SpaceTaskVerdict::Table,
            (
                SpaceTaskVerdict::TenantId,
                SpaceTaskVerdict::SpaceId,
                SpaceTaskVerdict::DeclineOfTaskId,
            ),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ));
}

fn task_verified_item() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTaskVerifiedItem::Table)
        .col(uuid(SpaceTaskVerifiedItem::Id).primary_key())
        .col(uuid(SpaceTaskVerifiedItem::TenantId))
        .col(uuid(SpaceTaskVerifiedItem::TaskResultId))
        .col(big_integer(SpaceTaskVerifiedItem::Number))
        .check((
            "space_task_verified_item_number_check",
            Expr::col(SpaceTaskVerifiedItem::Number).gte(1),
        ))
        .col(text(SpaceTaskVerifiedItem::What))
        .check((
            "space_task_verified_item_what_check",
            length(SpaceTaskVerifiedItem::What).between(1, TEXT_CEILING),
        ))
        .col(text(SpaceTaskVerifiedItem::AgentOutcome))
        .check((
            "space_task_verified_item_agent_outcome_check",
            Expr::col(SpaceTaskVerifiedItem::AgentOutcome).is_in(["pass", "fail", "not_run"]),
        ))
        .col(text_null(SpaceTaskVerifiedItem::Evidence))
        .check((
            "space_task_verified_item_evidence_check",
            Expr::col(SpaceTaskVerifiedItem::Evidence)
                .is_null()
                .or(length(SpaceTaskVerifiedItem::Evidence).between(1, TEXT_CEILING)),
        ))
        .col(big_integer_null(SpaceTaskVerifiedItem::EvidenceFileNumber))
        .check((
            "space_task_verified_item_evidence_file_number_check",
            Expr::col(SpaceTaskVerifiedItem::EvidenceFileNumber)
                .is_null()
                .or(Expr::col(SpaceTaskVerifiedItem::EvidenceFileNumber).gte(1)),
        ))
        .col(text_null(SpaceTaskVerifiedItem::TextFolded))
        .col(uuid_null(SpaceTaskVerifiedItem::CheckpointId))
        .col(timestamp_with_time_zone(SpaceTaskVerifiedItem::CreatedAt))
        .to_owned();
    verified_item_keys(&mut table);
    table
}

fn verified_item_keys(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("space_task_verified_item_task_result_id_number_key")
                .unique()
                .col(SpaceTaskVerifiedItem::TaskResultId)
                .col(SpaceTaskVerifiedItem::Number),
        )
        .index(
            Index::create()
                .name("space_task_verified_item_tenant_id_id_key")
                .unique()
                .col(SpaceTaskVerifiedItem::TenantId)
                .col(SpaceTaskVerifiedItem::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_task_verified_item_tenant_id_task_result_id_fkey",
            SpaceTaskVerifiedItem::Table,
            (
                SpaceTaskVerifiedItem::TenantId,
                SpaceTaskVerifiedItem::TaskResultId,
            ),
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_verified_item_tenant_id_checkpoint_id_fkey",
            SpaceTaskVerifiedItem::Table,
            (
                SpaceTaskVerifiedItem::TenantId,
                SpaceTaskVerifiedItem::CheckpointId,
            ),
            SpaceCheckpoint::Table,
            (SpaceCheckpoint::TenantId, SpaceCheckpoint::Id),
        ));
}

fn task_result_decision() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTaskResultDecision::Table)
        .col(uuid(SpaceTaskResultDecision::Id).primary_key())
        .col(uuid(SpaceTaskResultDecision::TenantId))
        .col(uuid(SpaceTaskResultDecision::TaskResultId))
        .col(big_integer(SpaceTaskResultDecision::Number))
        .col(text(SpaceTaskResultDecision::Choice))
        .col(text_null(SpaceTaskResultDecision::Reason))
        .col(text_null(SpaceTaskResultDecision::AlternativesRuledOut))
        .col(text_null(SpaceTaskResultDecision::DeadEnds))
        .col(text_null(SpaceTaskResultDecision::TextFolded))
        .col(uuid_null(SpaceTaskResultDecision::CheckpointId))
        .col(timestamp_with_time_zone(SpaceTaskResultDecision::CreatedAt))
        .index(
            Index::create()
                .name("space_task_result_decision_task_result_id_number_key")
                .unique()
                .col(SpaceTaskResultDecision::TaskResultId)
                .col(SpaceTaskResultDecision::Number),
        )
        .foreign_key(&mut composite_fk(
            "space_task_result_decision_tenant_id_task_result_id_fkey",
            SpaceTaskResultDecision::Table,
            (
                SpaceTaskResultDecision::TenantId,
                SpaceTaskResultDecision::TaskResultId,
            ),
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_result_decision_tenant_id_checkpoint_id_fkey",
            SpaceTaskResultDecision::Table,
            (
                SpaceTaskResultDecision::TenantId,
                SpaceTaskResultDecision::CheckpointId,
            ),
            SpaceCheckpoint::Table,
            (SpaceCheckpoint::TenantId, SpaceCheckpoint::Id),
        ))
        .to_owned();
    decision_checks(&mut table);
    table
}

fn decision_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_result_decision_number_check",
            Expr::col(SpaceTaskResultDecision::Number).gte(1),
        ))
        .check((
            "space_task_result_decision_choice_check",
            length(SpaceTaskResultDecision::Choice).between(1, TEXT_CEILING),
        ));
    for (name, column) in [
        (
            "space_task_result_decision_reason_check",
            SpaceTaskResultDecision::Reason,
        ),
        (
            "space_task_result_decision_alternatives_ruled_out_check",
            SpaceTaskResultDecision::AlternativesRuledOut,
        ),
        (
            "space_task_result_decision_dead_ends_check",
            SpaceTaskResultDecision::DeadEnds,
        ),
    ] {
        table.check((
            name,
            Expr::col(column)
                .is_null()
                .or(length(column).between(1, TEXT_CEILING)),
        ));
    }
}

fn task_result_open_note() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTaskResultOpenNote::Table)
        .col(uuid(SpaceTaskResultOpenNote::Id).primary_key())
        .col(uuid(SpaceTaskResultOpenNote::TenantId))
        .col(uuid(SpaceTaskResultOpenNote::TaskResultId))
        .col(big_integer(SpaceTaskResultOpenNote::Number))
        .col(text(SpaceTaskResultOpenNote::Kind))
        .col(text(SpaceTaskResultOpenNote::Text))
        .col(text_null(SpaceTaskResultOpenNote::IfHappens))
        .col(text_null(SpaceTaskResultOpenNote::TextFolded))
        .col(uuid_null(SpaceTaskResultOpenNote::PassageFileId))
        .col(big_integer_null(SpaceTaskResultOpenNote::PassageVersion))
        .col(big_integer_null(SpaceTaskResultOpenNote::PassageStart))
        .col(big_integer_null(SpaceTaskResultOpenNote::PassageEnd))
        .col(text_null(SpaceTaskResultOpenNote::PassageQuote))
        .col(uuid_null(SpaceTaskResultOpenNote::CheckpointId))
        .col(timestamp_with_time_zone(SpaceTaskResultOpenNote::CreatedAt))
        .index(
            Index::create()
                .name("space_task_result_open_note_task_result_id_number_key")
                .unique()
                .col(SpaceTaskResultOpenNote::TaskResultId)
                .col(SpaceTaskResultOpenNote::Number),
        )
        .foreign_key(&mut composite_fk(
            "space_task_result_open_note_tenant_id_task_result_id_fkey",
            SpaceTaskResultOpenNote::Table,
            (
                SpaceTaskResultOpenNote::TenantId,
                SpaceTaskResultOpenNote::TaskResultId,
            ),
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_result_open_note_tenant_id_checkpoint_id_fkey",
            SpaceTaskResultOpenNote::Table,
            (
                SpaceTaskResultOpenNote::TenantId,
                SpaceTaskResultOpenNote::CheckpointId,
            ),
            SpaceCheckpoint::Table,
            (SpaceCheckpoint::TenantId, SpaceCheckpoint::Id),
        ))
        .to_owned();
    open_note_checks(&mut table);
    table
}

fn open_note_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_result_open_note_number_check",
            Expr::col(SpaceTaskResultOpenNote::Number).gte(1),
        ))
        .check((
            "space_task_result_open_note_kind_check",
            Expr::col(SpaceTaskResultOpenNote::Kind).is_in(["note", "watch_for"]),
        ))
        .check((
            "space_task_result_open_note_text_check",
            length(SpaceTaskResultOpenNote::Text).between(1, TEXT_CEILING),
        ))
        .check((
            "space_task_result_open_note_if_happens_check",
            Expr::col(SpaceTaskResultOpenNote::IfHappens)
                .is_null()
                .or(length(SpaceTaskResultOpenNote::IfHappens).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_task_result_open_note_if_happens_kind_check",
            Expr::col(SpaceTaskResultOpenNote::IfHappens)
                .is_null()
                .or(Expr::col(SpaceTaskResultOpenNote::Kind).eq("watch_for")),
        ))
        // No foreign key: a deleted file leaves its notes, which then read without a passage.
        .check((
            "space_task_result_open_note_passage_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageFileId).is_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageVersion).is_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageStart).is_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageEnd).is_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageQuote).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageFileId).is_not_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageVersion).is_not_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageStart).is_not_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageEnd).is_not_null())
                        .add(Expr::col(SpaceTaskResultOpenNote::PassageQuote).is_not_null())
                        .add(
                            Expr::col(SpaceTaskResultOpenNote::PassageVersion)
                                .gte(1)
                                .and(Expr::col(SpaceTaskResultOpenNote::PassageStart).gte(1))
                                .and(
                                    Expr::col(SpaceTaskResultOpenNote::PassageEnd)
                                        .gte(Expr::col(SpaceTaskResultOpenNote::PassageStart)),
                                )
                                .and(
                                    length(SpaceTaskResultOpenNote::PassageQuote)
                                        .between(1, LINE_CEILING),
                                )
                                .and(Expr::col(SpaceTaskResultOpenNote::Kind).eq("note")),
                        ),
                ),
        ));
}

fn task_verified_outcome() -> TableCreateStatement {
    Table::create()
        .table(SpaceTaskVerifiedOutcome::Table)
        .col(uuid(SpaceTaskVerifiedOutcome::Id).primary_key())
        .col(uuid(SpaceTaskVerifiedOutcome::TenantId))
        .col(uuid(SpaceTaskVerifiedOutcome::VerifiedItemId))
        .col(big_integer(SpaceTaskVerifiedOutcome::Sequence))
        .check((
            "space_task_verified_outcome_sequence_check",
            Expr::col(SpaceTaskVerifiedOutcome::Sequence).gte(1),
        ))
        .col(boolean(SpaceTaskVerifiedOutcome::Pass))
        .col(boolean(SpaceTaskVerifiedOutcome::Independent))
        .col(uuid(SpaceTaskVerifiedOutcome::PersonId))
        .col(uuid_null(SpaceTaskVerifiedOutcome::AgentId))
        .col(text_null(SpaceTaskVerifiedOutcome::Evidence))
        .check((
            "space_task_verified_outcome_evidence_check",
            Expr::col(SpaceTaskVerifiedOutcome::Evidence)
                .is_null()
                .or(byte_length(SpaceTaskVerifiedOutcome::Evidence).between(1, LINK_CEILING)),
        ))
        .col(text_null(SpaceTaskVerifiedOutcome::Note))
        .check((
            "space_task_verified_outcome_note_check",
            Expr::col(SpaceTaskVerifiedOutcome::Note)
                .is_null()
                .or(length(SpaceTaskVerifiedOutcome::Note).between(1, TEXT_CEILING)),
        ))
        .col(timestamp_with_time_zone(
            SpaceTaskVerifiedOutcome::CreatedAt,
        ))
        .index(
            Index::create()
                .name("space_task_verified_outcome_verified_item_id_sequence_key")
                .unique()
                .col(SpaceTaskVerifiedOutcome::VerifiedItemId)
                .col(SpaceTaskVerifiedOutcome::Sequence),
        )
        .foreign_key(&mut composite_fk(
            "space_task_verified_outcome_tenant_id_verified_item_id_fkey",
            SpaceTaskVerifiedOutcome::Table,
            (
                SpaceTaskVerifiedOutcome::TenantId,
                SpaceTaskVerifiedOutcome::VerifiedItemId,
            ),
            SpaceTaskVerifiedItem::Table,
            (SpaceTaskVerifiedItem::TenantId, SpaceTaskVerifiedItem::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_verified_outcome_tenant_id_person_id_fkey",
            SpaceTaskVerifiedOutcome::Table,
            (
                SpaceTaskVerifiedOutcome::TenantId,
                SpaceTaskVerifiedOutcome::PersonId,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

fn checkpoint() -> TableCreateStatement {
    Table::create()
        .table(SpaceCheckpoint::Table)
        .col(uuid(SpaceCheckpoint::Id).primary_key())
        .col(uuid(SpaceCheckpoint::TenantId))
        .col(uuid(SpaceCheckpoint::TaskId))
        .col(uuid(SpaceCheckpoint::AgentId))
        .col(text(SpaceCheckpoint::Headline))
        .col(text_null(SpaceCheckpoint::Body))
        .col(big_integer_null(SpaceCheckpoint::StepsDone))
        .col(big_integer_null(SpaceCheckpoint::StepsOf))
        .col(big_integer(SpaceCheckpoint::Chapter))
        .check((
            "space_checkpoint_headline_check",
            length(SpaceCheckpoint::Headline).between(1, LINE_CEILING),
        ))
        .check((
            "space_checkpoint_body_check",
            Expr::col(SpaceCheckpoint::Body)
                .is_null()
                .or(length(SpaceCheckpoint::Body).lte(TEXT_CEILING)),
        ))
        .check((
            "space_checkpoint_chapter_check",
            Expr::col(SpaceCheckpoint::Chapter).gte(2),
        ))
        .check(
            Expr::col(SpaceCheckpoint::StepsDone)
                .is_null()
                .and(Expr::col(SpaceCheckpoint::StepsOf).is_null())
                .or(Expr::col(SpaceCheckpoint::StepsDone)
                    .is_not_null()
                    .and(Expr::col(SpaceCheckpoint::StepsOf).is_not_null())
                    .and(Expr::col(SpaceCheckpoint::StepsDone).gte(0))
                    .and(Expr::col(SpaceCheckpoint::StepsOf).gte(1))
                    .and(
                        Expr::col(SpaceCheckpoint::StepsDone)
                            .lte(Expr::col(SpaceCheckpoint::StepsOf)),
                    )),
        )
        .col(timestamp_with_time_zone(SpaceCheckpoint::CreatedAt))
        .index(
            Index::create()
                .name("space_checkpoint_tenant_id_id_key")
                .unique()
                .col(SpaceCheckpoint::TenantId)
                .col(SpaceCheckpoint::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_checkpoint_tenant_id_task_id_fkey",
            SpaceCheckpoint::Table,
            (SpaceCheckpoint::TenantId, SpaceCheckpoint::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .to_owned()
}

fn goal_plan() -> TableCreateStatement {
    use SpaceGoalPlan::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(SpaceId))
        .col(uuid(GoalId))
        .col(big_integer(Number))
        .col(big_integer(Base))
        .col(text(Reason))
        .col(big_integer_null(RoundCap))
        .col(uuid(AgentId))
        .col(uuid(PersonId))
        .col(timestamp_with_time_zone(CreatedAt))
        .index(
            Index::create()
                .name("space_goal_plan_goal_id_number_key")
                .unique()
                .col(GoalId)
                .col(Number),
        )
        .index(
            Index::create()
                .name("space_goal_plan_tenant_id_id_key")
                .unique()
                .col(TenantId)
                .col(Id),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_plan_tenant_id_space_id_goal_id_fkey",
            Table,
            (TenantId, SpaceId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_tenant_id_person_id_fkey",
            Table,
            (TenantId, PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .check(("space_goal_plan_number_check", Expr::col(Number).gte(1)))
        .check(("space_goal_plan_base_check", Expr::col(Base).gte(0)))
        .check((
            "space_goal_plan_reason_check",
            length(Reason).between(1, TEXT_CEILING),
        ))
        .check((
            "space_goal_plan_round_cap_check",
            Expr::col(RoundCap).is_null().or(Expr::col(RoundCap).gte(1)),
        ))
        .to_owned()
}

fn goal_plan_milestone() -> TableCreateStatement {
    use SpaceGoalPlanMilestone::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(PlanId))
        .col(big_integer(Number))
        .col(uuid(TenantId))
        .col(integer(Position))
        .col(text(Name))
        .primary_key(
            Index::create()
                .name("space_goal_plan_milestone_pkey")
                .col(PlanId)
                .col(Number),
        )
        .index(
            Index::create()
                .name("space_goal_plan_milestone_tenant_id_plan_id_number_key")
                .unique()
                .col(TenantId)
                .col(PlanId)
                .col(Number),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_plan_milestone_tenant_id_plan_id_fkey",
            Table,
            (TenantId, PlanId),
            SpaceGoalPlan::Table,
            (SpaceGoalPlan::TenantId, SpaceGoalPlan::Id),
        ))
        .check((
            "space_goal_plan_milestone_number_check",
            Expr::col(Number).gte(1),
        ))
        .check((
            "space_goal_plan_milestone_position_check",
            Expr::col(Position).gte(0),
        ))
        .check((
            "space_goal_plan_milestone_name_check",
            length(Name).between(1, LINE_CEILING),
        ))
        .to_owned()
}

fn goal_plan_milestone_check() -> TableCreateStatement {
    use SpaceGoalPlanMilestoneCheck::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(PlanId))
        .col(big_integer(Number))
        .col(uuid(TenantId))
        .col(uuid(CheckId))
        .primary_key(
            Index::create()
                .name("space_goal_plan_milestone_check_pkey")
                .col(PlanId)
                .col(Number)
                .col(CheckId),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_plan_milestone_check_tenant_id_plan_id_number_fkey",
            Table,
            (TenantId, PlanId, Number),
            SpaceGoalPlanMilestone::Table,
            (
                SpaceGoalPlanMilestone::TenantId,
                SpaceGoalPlanMilestone::PlanId,
                SpaceGoalPlanMilestone::Number,
            ),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_milestone_check_tenant_id_check_id_fkey",
            Table,
            (TenantId, CheckId),
            SpaceGoalCheck::Table,
            (SpaceGoalCheck::TenantId, SpaceGoalCheck::Id),
        ))
        .to_owned()
}

fn goal_plan_item() -> TableCreateStatement {
    use SpaceGoalPlanItem::*;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(PlanId))
        .col(uuid(TaskId))
        .col(uuid(TenantId))
        .col(integer(Position))
        .col(big_integer_null(MilestoneNumber))
        .col(uuid(ForPersonId))
        .col(uuid_null(FollowsUpId))
        .col(text_null(Brief))
        .col(boolean(Created))
        .primary_key(
            Index::create()
                .name("space_goal_plan_item_pkey")
                .col(PlanId)
                .col(TaskId),
        )
        .index(
            Index::create()
                .name("space_goal_plan_item_tenant_id_plan_id_task_id_key")
                .unique()
                .col(TenantId)
                .col(PlanId)
                .col(TaskId),
        )
        .check((
            "space_goal_plan_item_position_check",
            Expr::col(Position).gte(0),
        ))
        .check((
            "space_goal_plan_item_brief_check",
            Expr::col(Brief)
                .is_null()
                .or(length(Brief).between(1, TEXT_CEILING)),
        ))
        .to_owned();
    goal_plan_item_foreign_keys(&mut table);
    table
}

fn goal_plan_item_foreign_keys(table: &mut TableCreateStatement) {
    use SpaceGoalPlanItem::*;
    table
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_tenant_id_plan_id_fkey",
            Table,
            (TenantId, PlanId),
            SpaceGoalPlan::Table,
            (SpaceGoalPlan::TenantId, SpaceGoalPlan::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_tenant_id_task_id_fkey",
            Table,
            (TenantId, TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_tenant_id_for_person_id_fkey",
            Table,
            (TenantId, ForPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_tenant_id_follows_up_id_fkey",
            Table,
            (TenantId, FollowsUpId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_tenant_id_plan_id_milestone_number_fkey",
            Table,
            (TenantId, PlanId, MilestoneNumber),
            SpaceGoalPlanMilestone::Table,
            (
                SpaceGoalPlanMilestone::TenantId,
                SpaceGoalPlanMilestone::PlanId,
                SpaceGoalPlanMilestone::Number,
            ),
        ));
}

fn goal_plan_item_check() -> TableCreateStatement {
    use SpaceGoalPlanItemCheck::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(PlanId))
        .col(uuid(TaskId))
        .col(uuid(TenantId))
        .col(uuid(CheckId))
        .col(boolean(Verifies))
        .primary_key(
            Index::create()
                .name("space_goal_plan_item_check_pkey")
                .col(PlanId)
                .col(TaskId)
                .col(CheckId),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_check_tenant_id_plan_id_task_id_fkey",
            Table,
            (TenantId, PlanId, TaskId),
            SpaceGoalPlanItem::Table,
            (
                SpaceGoalPlanItem::TenantId,
                SpaceGoalPlanItem::PlanId,
                SpaceGoalPlanItem::TaskId,
            ),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_item_check_tenant_id_check_id_fkey",
            Table,
            (TenantId, CheckId),
            SpaceGoalCheck::Table,
            (SpaceGoalCheck::TenantId, SpaceGoalCheck::Id),
        ))
        .to_owned()
}

fn goal_plan_drop() -> TableCreateStatement {
    use SpaceGoalPlanDrop::*;
    TableBuilder::create()
        .table(Table)
        .col(uuid(PlanId))
        .col(uuid(TaskId))
        .col(uuid(TenantId))
        .col(text(Outcome))
        .primary_key(
            Index::create()
                .name("space_goal_plan_drop_pkey")
                .col(PlanId)
                .col(TaskId),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_plan_drop_tenant_id_plan_id_fkey",
            Table,
            (TenantId, PlanId),
            SpaceGoalPlan::Table,
            (SpaceGoalPlan::TenantId, SpaceGoalPlan::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_plan_drop_tenant_id_task_id_fkey",
            Table,
            (TenantId, TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .check((
            "space_goal_plan_drop_outcome_check",
            Expr::col(Outcome).is_in(["canceled", "left_out"]),
        ))
        .to_owned()
}

async fn goal_plan_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for definition in [
        index(
            "space_goal_plan_space_id_idx",
            SpaceGoalPlan::Table,
            [SpaceGoalPlan::SpaceId],
        ),
        index(
            "space_goal_plan_item_task_id_idx",
            SpaceGoalPlanItem::Table,
            [SpaceGoalPlanItem::TaskId],
        ),
        index(
            "space_goal_plan_item_follows_up_id_idx",
            SpaceGoalPlanItem::Table,
            [SpaceGoalPlanItem::FollowsUpId],
        ),
        index(
            "space_goal_plan_item_check_check_id_task_id_idx",
            SpaceGoalPlanItemCheck::Table,
            [
                SpaceGoalPlanItemCheck::CheckId,
                SpaceGoalPlanItemCheck::TaskId,
            ],
        ),
        index(
            "space_goal_plan_item_check_task_id_idx",
            SpaceGoalPlanItemCheck::Table,
            [SpaceGoalPlanItemCheck::TaskId],
        ),
        index(
            "space_goal_plan_drop_task_id_plan_id_idx",
            SpaceGoalPlanDrop::Table,
            [SpaceGoalPlanDrop::TaskId, SpaceGoalPlanDrop::PlanId],
        ),
    ] {
        manager.create_index(definition).await?;
    }
    goal_plan_tenant_indexes(manager).await
}

async fn goal_plan_tenant_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for definition in [
        index(
            "space_goal_plan_tenant_id_goal_id_number_idx",
            SpaceGoalPlan::Table,
            [
                SpaceGoalPlan::TenantId,
                SpaceGoalPlan::GoalId,
                SpaceGoalPlan::Number,
            ],
        ),
        index(
            "space_goal_plan_milestone_check_tenant_id_plan_id_number_idx",
            SpaceGoalPlanMilestoneCheck::Table,
            [
                SpaceGoalPlanMilestoneCheck::TenantId,
                SpaceGoalPlanMilestoneCheck::PlanId,
                SpaceGoalPlanMilestoneCheck::Number,
            ],
        ),
        index(
            "space_goal_plan_item_check_tenant_id_plan_id_task_id_idx",
            SpaceGoalPlanItemCheck::Table,
            [
                SpaceGoalPlanItemCheck::TenantId,
                SpaceGoalPlanItemCheck::PlanId,
                SpaceGoalPlanItemCheck::TaskId,
            ],
        ),
        index(
            "space_goal_plan_drop_tenant_id_plan_id_task_id_idx",
            SpaceGoalPlanDrop::Table,
            [
                SpaceGoalPlanDrop::TenantId,
                SpaceGoalPlanDrop::PlanId,
                SpaceGoalPlanDrop::TaskId,
            ],
        ),
    ] {
        manager.create_index(definition).await?;
    }
    Ok(())
}

fn task_reason_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_state_reason_code_values_check",
            Expr::col(SpaceTask::StateReasonCode)
                .is_null()
                .eq(Expr::col(SpaceTask::StateReasonValues).is_null()),
        ))
        .check((
            "space_task_state_reason_code_check",
            length(SpaceTask::StateReasonCode).between(1, 100),
        ))
        .check((
            "space_task_state_reason_words_code_check",
            Expr::col(SpaceTask::StateReason)
                .is_null()
                .or(Expr::col(SpaceTask::StateReasonCode).is_null()),
        ));
}

async fn create_member_suggestions(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceMemberSuggestion as S;
    manager.create_table(member_suggestion()).await?;
    manager.create_table(member_suggestion_anchor()).await?;
    manager
        .create_index(index(
            "space_member_suggestion_tenant_id_space_id_task_id_number_idx",
            S::Table,
            [S::TenantId, S::SpaceId, S::TaskId, S::Number],
        ))
        .await?;
    manager
        .create_index(index(
            "space_member_suggestion_tenant_id_space_id_goal_id_number_idx",
            S::Table,
            [S::TenantId, S::SpaceId, S::GoalId, S::Number],
        ))
        .await?;
    manager
        .create_index(
            index(
                "space_member_suggestion_unanswered_task_idx",
                S::Table,
                [S::TenantId, S::SpaceId, S::TaskId, S::PickedUpAt, S::Number],
            )
            .and_where(
                Expr::col(S::PickedUpAt)
                    .is_not_null()
                    .and(Expr::col(S::WithdrawnAt).is_null())
                    .and(Expr::col(S::AddressedAt).is_null())
                    .and(Expr::col(S::DeclinedAt).is_null()),
            )
            .to_owned(),
        )
        .await?;
    Ok(())
}

fn member_suggestion() -> TableCreateStatement {
    use SpaceMemberSuggestion as S;
    let mut table = TableBuilder::create()
        .table(S::Table)
        .col(uuid(S::Id).primary_key())
        .col(uuid(S::TenantId))
        .col(uuid(S::SpaceId))
        .col(big_integer(S::Number))
        .col(text_uniq(S::LinkToken))
        .col(uuid_null(S::TaskId))
        .col(uuid_null(S::GoalId))
        .col(uuid(S::AuthorPersonId))
        .col(uuid_null(S::RelayedByAgentId))
        .col(uuid_null(S::RecipientAgentId))
        .col(uuid_null(S::RecipientPursuitId))
        .col(text(S::Words))
        .col(timestamp_with_time_zone(S::CreatedAt))
        .col(timestamp_with_time_zone(S::UpdatedAt))
        .col(timestamp_with_time_zone(S::SentAt))
        .col(timestamp_with_time_zone_null(S::PickedUpAt))
        .col(timestamp_with_time_zone_null(S::WithdrawnAt))
        .col(timestamp_with_time_zone_null(S::ReadBackAt))
        .col(text_null(S::ReadBackLine))
        .col(uuid_null(S::CorrectsId))
        .col(timestamp_with_time_zone_null(S::AddressedAt))
        .col(uuid_null(S::AnsweringAgentId))
        .col(timestamp_with_time_zone_null(S::DeclinedAt))
        .col(text_null(S::AddressedByKind))
        .col(uuid_null(S::AddressedById))
        .col(big_integer_null(S::AddressedByNumber))
        .col(text_null(S::DeclineReason))
        .to_owned();
    member_suggestion_indexes(&mut table);
    member_suggestion_answer_checks(&mut table);
    member_suggestion_anchor_fks(&mut table);
    table
}

fn member_suggestion_indexes(table: &mut TableCreateStatement) {
    use SpaceMemberSuggestion as S;
    table
        .check((
            "space_member_suggestion_words_check",
            length(S::Words).between(1, 2000),
        ))
        .check((
            "space_member_suggestion_target_check",
            Expr::col(S::TaskId)
                .is_not_null()
                .and(Expr::col(S::GoalId).is_null())
                .or(Expr::col(S::TaskId)
                    .is_null()
                    .and(Expr::col(S::GoalId).is_not_null())),
        ))
        .check((
            "space_member_suggestion_goal_pursuit_check",
            Expr::col(S::GoalId)
                .is_null()
                .or(Expr::col(S::RecipientPursuitId).is_not_null()),
        ))
        .check((
            "space_member_suggestion_read_back_pair_check",
            Expr::col(S::ReadBackAt)
                .is_null()
                .eq(Expr::col(S::ReadBackLine).is_null()),
        ))
        .check((
            "space_member_suggestion_read_back_line_check",
            Expr::col(S::ReadBackLine)
                .is_null()
                .or(length(S::ReadBackLine).between(1, 2000)),
        ))
        .check((
            "space_member_suggestion_goal_only_fields_check",
            Expr::col(S::GoalId)
                .is_not_null()
                .or(Expr::col(S::RecipientPursuitId)
                    .is_null()
                    .and(Expr::col(S::ReadBackAt).is_null())
                    .and(Expr::col(S::ReadBackLine).is_null())
                    .and(Expr::col(S::CorrectsId).is_null())),
        ))
        .index(
            Index::create()
                .name("space_member_suggestion_space_id_number_key")
                .col(S::SpaceId)
                .col(S::Number)
                .unique(),
        )
        .index(
            Index::create()
                .name("space_member_suggestion_tenant_id_id_key")
                .col(S::TenantId)
                .col(S::Id)
                .unique(),
        );
}

fn member_suggestion_anchor_fks(table: &mut TableCreateStatement) {
    use SpaceMemberSuggestion as S;
    table
        .foreign_key(&mut composite_fk(
            "space_member_suggestion_task_id_fkey",
            S::Table,
            (S::TenantId, S::SpaceId, S::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_member_suggestion_goal_id_fkey",
            S::Table,
            (S::TenantId, S::SpaceId, S::GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_member_suggestion_recipient_pursuit_id_fkey",
            S::Table,
            (S::TenantId, S::RecipientPursuitId),
            SpaceGoalPursuit::Table,
            (SpaceGoalPursuit::TenantId, SpaceGoalPursuit::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_member_suggestion_corrects_id_fkey",
            S::Table,
            (S::TenantId, S::CorrectsId),
            S::Table,
            (S::TenantId, S::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_member_suggestion_author_person_id_fkey",
            S::Table,
            (S::TenantId, S::AuthorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn member_suggestion_answer_checks(table: &mut TableCreateStatement) {
    use SpaceMemberSuggestion as S;
    table
        .check((
            "space_member_suggestion_answer_exclusive_check",
            Expr::col(S::AddressedAt)
                .is_null()
                .or(Expr::col(S::DeclinedAt).is_null()),
        ))
        .check((
            "space_member_suggestion_addressed_by_kind_check",
            Expr::col(S::AddressedByKind)
                .is_null()
                .or(Expr::col(S::AddressedByKind).is_in([
                    "checkpoint",
                    "decision",
                    "plan_revision",
                ])),
        ))
        .check((
            "space_member_suggestion_addressed_by_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(S::AddressedAt).is_null())
                        .add(Expr::col(S::AddressedByKind).is_null())
                        .add(Expr::col(S::AddressedById).is_null())
                        .add(Expr::col(S::AddressedByNumber).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(S::AddressedAt).is_not_null())
                        .add(Expr::col(S::AddressedByKind).is_not_null())
                        .add(
                            Expr::col(S::AddressedById)
                                .is_not_null()
                                .and(Expr::col(S::AddressedByNumber).is_null())
                                .or(Expr::col(S::AddressedById)
                                    .is_null()
                                    .and(Expr::col(S::AddressedByNumber).is_not_null())),
                        ),
                ),
        ))
        .check((
            "space_member_suggestion_decline_reason_check",
            Expr::col(S::DeclineReason)
                .is_null()
                .or(length(S::DeclineReason).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_member_suggestion_declined_pair_check",
            Expr::col(S::DeclinedAt)
                .is_null()
                .eq(Expr::col(S::DeclineReason).is_null()),
        ));
}

fn member_suggestion_anchor() -> TableCreateStatement {
    use SpaceMemberSuggestion as S;
    use SpaceMemberSuggestionAnchor as A;
    let mut table = TableBuilder::create()
        .table(A::Table)
        .col(uuid(A::TenantId))
        .col(uuid(A::SpaceId))
        .col(uuid(A::SuggestionId))
        .col(big_integer(A::Position))
        .col(text(A::KeyKind))
        .col(uuid_null(A::RecordId))
        .col(big_integer_null(A::RecordNumber))
        .col(big_integer(A::Revision))
        .col(timestamp_with_time_zone(A::CreatedAt))
        .primary_key(
            Index::create()
                .name("space_member_suggestion_anchor_pkey")
                .col(A::SuggestionId)
                .col(A::Position),
        )
        .foreign_key(&mut composite_fk(
            "space_member_suggestion_anchor_suggestion_id_fkey",
            A::Table,
            (A::TenantId, A::SuggestionId),
            S::Table,
            (S::TenantId, S::Id),
        ))
        .to_owned();
    member_suggestion_anchor_checks(&mut table);
    table
}

fn member_suggestion_anchor_checks(table: &mut TableCreateStatement) {
    use SpaceMemberSuggestionAnchor as A;
    table
        .check((
            "space_member_suggestion_anchor_record_check",
            Expr::col(A::RecordId)
                .is_null()
                .and(Expr::col(A::RecordNumber).is_not_null())
                .or(Expr::col(A::RecordId)
                    .is_not_null()
                    .and(Expr::col(A::RecordNumber).is_null())),
        ))
        .check((
            "space_member_suggestion_anchor_revision_check",
            Expr::col(A::Revision).gte(1),
        ))
        .check((
            "space_member_suggestion_anchor_key_kind_check",
            Expr::col(A::KeyKind).is_in([
                "task",
                "file",
                "checkpoint",
                "decision",
                "verified_item",
                "request",
                "goal",
                "check",
                "milestone",
                "round",
            ]),
        ));
}
