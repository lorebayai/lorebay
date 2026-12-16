use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null, uuid_uniq,
};

use super::identifiers::*;
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(task()).await?;
        manager.create_table(task_result()).await?;
        manager.create_table(checkpoint()).await?;
        manager
            .create_index(index(
                "space_task_state_claim_lapses_at_idx",
                SpaceTask::Table,
                [SpaceTask::State, SpaceTask::ClaimLapsesAt],
            ))
            .await?;
        manager
            .create_index(index(
                "space_task_parent_id_space_id_idx",
                SpaceTask::Table,
                [SpaceTask::ParentId, SpaceTask::SpaceId],
            ))
            .await?;
        manager
            .create_index(index(
                "space_task_space_activity",
                SpaceTask::Table,
                [SpaceTask::SpaceId, SpaceTask::LastActivityAt],
            ))
            .await?;
        manager
            .create_index(index(
                "space_task_space_person",
                SpaceTask::Table,
                [SpaceTask::SpaceId, SpaceTask::PersonId, SpaceTask::State],
            ))
            .await?;
        manager
            .create_index(index(
                "space_checkpoint_task_time",
                SpaceCheckpoint::Table,
                [SpaceCheckpoint::TaskId, SpaceCheckpoint::CreatedAt],
            ))
            .await?;
        manager
            .create_index(
                index(
                    "space_checkpoint_task_chapter",
                    SpaceCheckpoint::Table,
                    [SpaceCheckpoint::TaskId, SpaceCheckpoint::Chapter],
                )
                .unique()
                .to_owned(),
            )
            .await?;
        Ok(())
    }
}

fn task() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTask::Table)
        .col(uuid(SpaceTask::Id).primary_key())
        .col(uuid(SpaceTask::SpaceId))
        .col(big_integer(SpaceTask::Number))
        .col(uuid_uniq(SpaceTask::RandomId))
        .col(uuid(SpaceTask::PersonId))
        .col(uuid_null(SpaceTask::AgentId))
        .col(uuid_null(SpaceTask::Holder))
        .col(uuid_null(SpaceTask::HoldingSignInId))
        .col(text_null(SpaceTask::HoldingSessionKey))
        .col(timestamp_with_time_zone_null(SpaceTask::ClaimedAt))
        .col(timestamp_with_time_zone_null(SpaceTask::ClaimLapsesAt))
        .col(timestamp_with_time_zone_null(SpaceTask::ClaimLapsedAt))
        .col(uuid_null(SpaceTask::LapsedHolder))
        .col(timestamp_with_time_zone(SpaceTask::LastHolderWriteAt))
        .col(boolean(SpaceTask::Quiet).default(false))
        .col(uuid_null(SpaceTask::ParentId))
        .col(uuid_null(SpaceTask::PlannerPersonId))
        .col(uuid_null(SpaceTask::PlannerAgentId))
        .col(text_null(SpaceTask::StateReason))
        .col(uuid_null(SpaceTask::StateChangedBy))
        .col(uuid_null(SpaceTask::StateChangedAgentId))
        .col(timestamp_with_time_zone(SpaceTask::StateChangedAt))
        .col(timestamp_with_time_zone(SpaceTask::CreatedAt))
        .col(text(SpaceTask::Title))
        .col(text(SpaceTask::State))
        .col(text(SpaceTask::Result).default(""))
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
    task_checks(&mut table);
    task_holding_session_checks(&mut table);
    table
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
                .name("space_task_id_space")
                .unique()
                .col(SpaceTask::Id)
                .col(SpaceTask::SpaceId),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_task_parent_id_space_id_fkey")
                .from(SpaceTask::Table, (SpaceTask::ParentId, SpaceTask::SpaceId))
                .to(SpaceTask::Table, (SpaceTask::Id, SpaceTask::SpaceId))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut task_space_key());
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

fn task_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_title_check",
            length(SpaceTask::Title).between(1, 200),
        ))
        .check((
            "space_task_state_reason_check",
            Expr::col(SpaceTask::StateReason)
                .is_null()
                .or(length(SpaceTask::StateReason).between(1, 2000)),
        ))
        .check((
            "space_task_result_check",
            length(SpaceTask::Result).lte(100000),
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
                    .eq(Expr::col(SpaceTask::StateReason).is_not_null())),
        )
        .check((
            "space_task_latest_checkpoint_headline_check",
            Expr::col(SpaceTask::LatestCheckpointHeadline)
                .is_null()
                .or(length(SpaceTask::LatestCheckpointHeadline).between(1, 200)),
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

fn task_result() -> TableCreateStatement {
    Table::create()
        .table(SpaceTaskResult::Table)
        .col(uuid(SpaceTaskResult::Id).primary_key())
        .col(uuid(SpaceTaskResult::TaskId))
        .col(big_integer(SpaceTaskResult::Version))
        .col(text(SpaceTaskResult::Result))
        .check((
            "space_task_result_result_check",
            length(SpaceTaskResult::Result).lte(100000),
        ))
        .col(uuid(SpaceTaskResult::PersonId))
        .col(uuid(SpaceTaskResult::AgentId))
        .col(timestamp_with_time_zone(SpaceTaskResult::CreatedAt))
        .index(
            Index::create()
                .name("space_task_result_task_version")
                .unique()
                .col(SpaceTaskResult::TaskId)
                .col(SpaceTaskResult::Version),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpaceTaskResult::Table, SpaceTaskResult::TaskId)
                .to(SpaceTask::Table, SpaceTask::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}

fn checkpoint() -> TableCreateStatement {
    Table::create()
        .table(SpaceCheckpoint::Table)
        .col(uuid(SpaceCheckpoint::Id).primary_key())
        .col(uuid(SpaceCheckpoint::TaskId))
        .col(uuid(SpaceCheckpoint::AgentId))
        .col(text(SpaceCheckpoint::Headline))
        .col(text_null(SpaceCheckpoint::Body))
        .col(big_integer_null(SpaceCheckpoint::StepsDone))
        .col(big_integer_null(SpaceCheckpoint::StepsOf))
        .col(big_integer(SpaceCheckpoint::Chapter))
        .check((
            "space_checkpoint_headline_check",
            length(SpaceCheckpoint::Headline).between(1, 200),
        ))
        .check((
            "space_checkpoint_body_check",
            Expr::col(SpaceCheckpoint::Body)
                .is_null()
                .or(length(SpaceCheckpoint::Body).lte(20000)),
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
        .foreign_key(
            ForeignKey::create()
                .from(SpaceCheckpoint::Table, SpaceCheckpoint::TaskId)
                .to(SpaceTask::Table, SpaceTask::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}

fn task_space_key() -> ForeignKeyCreateStatement {
    ForeignKey::create()
        .from(SpaceTask::Table, SpaceTask::SpaceId)
        .to(Space::Table, Space::Id)
        .to_owned()
}
