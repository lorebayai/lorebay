use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, json_binary_null, text, text_null, text_uniq,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
};

use super::identifiers::*;
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(agent_file()).await?;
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
        .col(uuid(SpaceAgentFile::AgentId))
        .col(big_integer(SpaceAgentFile::Number))
        .col(text(SpaceAgentFile::FileName))
        .check((
            "space_agent_file_file_name_check",
            length(SpaceAgentFile::FileName).between(1, 255),
        ))
        .col(text(SpaceAgentFile::Summary))
        .check((
            "space_agent_file_summary_check",
            length(SpaceAgentFile::Summary).between(1, 500),
        ))
        .col(text(SpaceAgentFile::Role).default("requested"))
        .col(text_null(SpaceAgentFile::Text))
        .check(Expr::col(SpaceAgentFile::Role).is_in(["requested", "supporting"]))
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
    let mut text_storage_key = text_null(SpaceAgentFile::TextStorageKey);
    text_storage_key.unique_key();
    table
        .col(boolean(SpaceAgentFile::Scanned).default(false))
        .col(text_storage_key)
        .col(big_integer_null(SpaceAgentFile::TextSize))
        .col(big_integer_null(SpaceAgentFile::HiddenRuns))
        .col(big_integer(SpaceAgentFile::DeclaredSize))
        .col(big_integer(SpaceAgentFile::Received).default(0))
        .col(json_binary_null(SpaceAgentFile::Multipart))
        .col(timestamp_with_time_zone(SpaceAgentFile::ExpiresAt))
        .col(text_null(SpaceAgentFile::EndCode))
        .col(text_null(SpaceAgentFile::EndDetail))
        .check((
            "space_agent_file_end_detail_check",
            Expr::col(SpaceAgentFile::EndDetail)
                .is_null()
                .or(Expr::col(SpaceAgentFile::EndCode)
                    .is_not_null()
                    .and(length(SpaceAgentFile::EndDetail).between(1, 500))),
        ))
        .check((
            "space_agent_file_end_code_check",
            Expr::col(SpaceAgentFile::EndCode)
                .is_null()
                .or(Expr::col(SpaceAgentFile::EndCode).is_in([
                    "file.larger_than_declared",
                    "file.store_ended",
                    "file.secret_found",
                    "file.scan_unfinished",
                ])),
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
            Expr::col(SpaceAgentFile::DeclaredSize).gte(0),
        ));
    text_checks(table);
}

fn text_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_text_columns_check",
            Expr::col(SpaceAgentFile::TextStorageKey)
                .is_null()
                .eq(Expr::col(SpaceAgentFile::TextSize).is_null())
                .and(
                    Expr::col(SpaceAgentFile::TextStorageKey)
                        .is_null()
                        .eq(Expr::col(SpaceAgentFile::HiddenRuns).is_null()),
                ),
        ))
        .check((
            "space_agent_file_text_state_check",
            Expr::col(SpaceAgentFile::TextStorageKey)
                .is_not_null()
                .eq(Expr::col(SpaceAgentFile::CompletedAt)
                    .is_not_null()
                    .and(Expr::col(SpaceAgentFile::Scanned).eq(true))),
        ))
        .check((
            "space_agent_file_text_size_check",
            Expr::col(SpaceAgentFile::TextSize)
                .is_null()
                .or(Expr::col(SpaceAgentFile::TextSize).gte(0)),
        ))
        .check((
            "space_agent_file_hidden_runs_check",
            Expr::col(SpaceAgentFile::HiddenRuns)
                .is_null()
                .or(Expr::col(SpaceAgentFile::HiddenRuns).gte(0)),
        ));
}
