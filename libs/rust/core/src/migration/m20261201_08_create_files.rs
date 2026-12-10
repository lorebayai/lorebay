use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, json_binary_null, text, text_null, text_uniq,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
};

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
    let mut table = Table::create()
        .table(SpaceAgentFile::Table)
        .col(uuid(SpaceAgentFile::Id).primary_key())
        .col(uuid(SpaceAgentFile::SpaceId))
        .col(uuid(SpaceAgentFile::TaskId))
        .col(text(SpaceAgentFile::AgentName))
        .col(big_integer(SpaceAgentFile::Number))
        .col(text(SpaceAgentFile::FileName))
        .col(text(SpaceAgentFile::Summary))
        .col(text_uniq(SpaceAgentFile::StorageKey))
        .col(big_integer_null(SpaceAgentFile::Size))
        .col(timestamp_with_time_zone(SpaceAgentFile::CreatedAt))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::CompletedAt))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::RefusedAt))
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
        .to_owned();
    store_columns(&mut table);
    table
}

fn store_columns(table: &mut TableCreateStatement) {
    table
        .col(boolean(SpaceAgentFile::Scanned).default(false))
        .col(big_integer_null(SpaceAgentFile::DeclaredSize))
        .col(big_integer(SpaceAgentFile::Received).default(0))
        .col(json_binary_null(SpaceAgentFile::Multipart))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::ExpiresAt))
        .col(text_null(SpaceAgentFile::EndCode))
        .check((
            "space_agent_file_end_code_check",
            Expr::col(SpaceAgentFile::EndCode)
                .is_null()
                .or(Expr::col(SpaceAgentFile::EndCode)
                    .is_in(["file.larger_than_declared", "file.store_ended"])),
        ))
        .check((
            "space_agent_file_end_code_refused_at_check",
            Expr::col(SpaceAgentFile::EndCode)
                .is_null()
                .or(Expr::col(SpaceAgentFile::RefusedAt).is_not_null()),
        ))
        .check((
            "space_agent_file_received_check",
            Expr::col(SpaceAgentFile::Received).gte(0),
        ))
        .check((
            "space_agent_file_declared_size_check",
            Expr::col(SpaceAgentFile::DeclaredSize)
                .is_null()
                .or(Expr::col(SpaceAgentFile::DeclaredSize).gte(0)),
        ));
}

fn cleanup() -> TableCreateStatement {
    Table::create()
        .table(SpaceCleanup::Table)
        .col(uuid(SpaceCleanup::Id).primary_key())
        .col(text_uniq(SpaceCleanup::Name))
        .col(text_null(SpaceCleanup::Cursor))
        .col(timestamp_with_time_zone_null(SpaceCleanup::CutoffAt))
        .check(Expr::col(SpaceCleanup::Name).is_in(["abandoned_agent_files", "orphaned_files"]))
        .to_owned()
}

fn cleanup_file() -> TableCreateStatement {
    Table::create()
        .table(SpaceCleanupFile::Table)
        .col(uuid(SpaceCleanupFile::Id).primary_key())
        .col(uuid(SpaceCleanupFile::CleanupId))
        .col(text_uniq(SpaceCleanupFile::StorageKey))
        .foreign_key(
            ForeignKey::create()
                .from(SpaceCleanupFile::Table, SpaceCleanupFile::CleanupId)
                .to(SpaceCleanup::Table, SpaceCleanup::Id),
        )
        .to_owned()
}
