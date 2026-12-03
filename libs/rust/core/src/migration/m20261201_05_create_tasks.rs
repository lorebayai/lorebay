use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, big_integer_null, text, text_null, text_uniq};

use super::identifiers::*;
use super::index;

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
        Ok(())
    }
}

fn task() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTask::Table)
        .col(text(SpaceTask::Id).primary_key())
        .col(text(SpaceTask::SpaceId))
        .col(big_integer(SpaceTask::Number))
        .col(text_uniq(SpaceTask::RandomId))
        .col(text(SpaceTask::PersonId))
        .col(text_null(SpaceTask::AgentName))
        .col(text_null(SpaceTask::Holder))
        .col(text_null(SpaceTask::PlannerPersonId))
        .col(text_null(SpaceTask::PlannerAgentName))
        .col(text_null(SpaceTask::StateReason))
        .col(text(SpaceTask::StateChangedBy))
        .col(text_null(SpaceTask::StateChangedAgentName))
        .col(big_integer(SpaceTask::StateChangedAt))
        .col(text_null(SpaceTask::WaitingRequestId))
        .col(big_integer(SpaceTask::WorkRecorded).default(0))
        .col(big_integer(SpaceTask::CreatedAt))
        .col(text(SpaceTask::Title))
        .col(text(SpaceTask::State))
        .col(text(SpaceTask::Result).default(""))
        .col(big_integer(SpaceTask::ResultVersion).default(0))
        .col(big_integer_null(SpaceTask::StartedAt))
        .col(big_integer_null(SpaceTask::EndedAt))
        .col(big_integer(SpaceTask::LastActivityAt))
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
                .from(SpaceTask::Table, SpaceTask::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .to_owned();
    task_checks(&mut table);
    table
}

fn task_checks(table: &mut TableCreateStatement) {
    table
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
                .is_in(["waiting", "failed", "canceled"])
                .eq(Expr::col(SpaceTask::StateReason).is_not_null()),
        )
        .check(Expr::col(SpaceTask::WorkRecorded).is_in([0, 1]));
}

fn task_result() -> TableCreateStatement {
    Table::create()
        .table(SpaceTaskResult::Table)
        .col(text(SpaceTaskResult::Id).primary_key())
        .col(text(SpaceTaskResult::TaskId))
        .col(big_integer(SpaceTaskResult::Version))
        .col(text(SpaceTaskResult::Result))
        .col(text(SpaceTaskResult::PersonId))
        .col(text(SpaceTaskResult::AgentName))
        .col(big_integer(SpaceTaskResult::CreatedAt))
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
        .col(text(SpaceCheckpoint::Id).primary_key())
        .col(text(SpaceCheckpoint::TaskId))
        .col(text(SpaceCheckpoint::AgentName))
        .col(text(SpaceCheckpoint::Content))
        .col(big_integer(SpaceCheckpoint::CreatedAt))
        .foreign_key(
            ForeignKey::create()
                .from(SpaceCheckpoint::Table, SpaceCheckpoint::TaskId)
                .to(SpaceTask::Table, SpaceTask::Id)
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}
