use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, big_integer_null, text, text_null, text_uniq};

use super::identifiers::*;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(agent_file()).await?;
        manager.create_table(cleanup()).await?;
        manager.create_table(cleanup_file()).await?;
        manager
            .create_index(
                Index::create()
                    .name("space_cleanup_file_cleanup_id")
                    .table(SpaceCleanupFile::Table)
                    .col(SpaceCleanupFile::CleanupId)
                    .col(SpaceCleanupFile::Id)
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(index(
                "space_agent_file_task",
                SpaceAgentFile::Table,
                [SpaceAgentFile::TaskId],
            ))
            .await?;
        Ok(())
    }
}

fn agent_file() -> TableCreateStatement {
    Table::create()
        .table(SpaceAgentFile::Table)
        .col(text(SpaceAgentFile::Id).primary_key())
        .col(text(SpaceAgentFile::SpaceId))
        .col(text(SpaceAgentFile::TaskId))
        .col(text(SpaceAgentFile::AgentName))
        .col(big_integer(SpaceAgentFile::Number))
        .col(text(SpaceAgentFile::FileName))
        .col(text(SpaceAgentFile::Summary))
        .col(text_uniq(SpaceAgentFile::StorageKey))
        .col(big_integer_null(SpaceAgentFile::Size))
        .col(big_integer(SpaceAgentFile::CreatedAt))
        .col(big_integer_null(SpaceAgentFile::CompletedAt))
        .col(big_integer_null(SpaceAgentFile::RefusedAt))
        .index(
            Index::create()
                .name("space_agent_file_space_number")
                .unique()
                .col(SpaceAgentFile::SpaceId)
                .col(SpaceAgentFile::Number),
        )
        .check(
            Expr::col(SpaceAgentFile::CompletedAt)
                .is_null()
                .eq(Expr::col(SpaceAgentFile::Size).is_null()),
        )
        .check(
            Expr::col(SpaceAgentFile::RefusedAt)
                .is_null()
                .or(Expr::col(SpaceAgentFile::CompletedAt).is_null()),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpaceAgentFile::Table, SpaceAgentFile::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceAgentFile::Table,
                    (SpaceAgentFile::TaskId, SpaceAgentFile::SpaceId),
                )
                .to(SpaceTask::Table, (SpaceTask::Id, SpaceTask::SpaceId))
                .on_delete(ForeignKeyAction::Cascade),
        )
        .to_owned()
}

fn cleanup() -> TableCreateStatement {
    Table::create()
        .table(SpaceCleanup::Table)
        .col(text(SpaceCleanup::Id).primary_key())
        .col(text_uniq(SpaceCleanup::Name))
        .col(text_null(SpaceCleanup::Cursor))
        .col(big_integer_null(SpaceCleanup::CutoffAt))
        .check(Expr::col(SpaceCleanup::Name).is_in(["abandoned_agent_files", "orphaned_files"]))
        .to_owned()
}

fn cleanup_file() -> TableCreateStatement {
    Table::create()
        .table(SpaceCleanupFile::Table)
        .col(text(SpaceCleanupFile::Id).primary_key())
        .col(text(SpaceCleanupFile::CleanupId))
        .col(text_uniq(SpaceCleanupFile::StorageKey))
        .foreign_key(
            ForeignKey::create()
                .from(SpaceCleanupFile::Table, SpaceCleanupFile::CleanupId)
                .to(SpaceCleanup::Table, SpaceCleanup::Id),
        )
        .to_owned()
}
