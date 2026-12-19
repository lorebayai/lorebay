use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, json_binary_null, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::*;
use super::{composite_fk, index, length};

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
        manager.create_table(task_result_deliverable()).await?;
        manager
            .create_index(index(
                "space_task_result_deliverable_file_id_idx",
                SpaceTaskResultDeliverable::Table,
                [SpaceTaskResultDeliverable::FileId],
            ))
            .await?;
        Ok(())
    }
}

fn agent_file() -> TableCreateStatement {
    let mut storage_key = text_null(SpaceAgentFile::StorageKey);
    storage_key.unique_key();
    let mut table = Table::create()
        .table(SpaceAgentFile::Table)
        .col(uuid(SpaceAgentFile::Id).primary_key())
        .col(uuid(SpaceAgentFile::TenantId))
        .col(uuid(SpaceAgentFile::SpaceId))
        .col(uuid(SpaceAgentFile::TaskId))
        .col(uuid(SpaceAgentFile::AgentId))
        .col(uuid_null(SpaceAgentFile::RecordedForPersonId))
        .col(big_integer(SpaceAgentFile::Number))
        .col(text_null(SpaceAgentFile::FileName))
        .col(text_null(SpaceAgentFile::Summary))
        .col(text_null(SpaceAgentFile::Role))
        .col(text_null(SpaceAgentFile::Text))
        .col(storage_key)
        .col(big_integer_null(SpaceAgentFile::Size))
        .col(timestamp_with_time_zone(SpaceAgentFile::CreatedAt))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::CompletedAt))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::RefusedAt))
        .to_owned();
    agent_file_keys(&mut table);
    file_checks(&mut table);
    store_columns(&mut table);
    link_columns(&mut table);
    table
}

fn agent_file_keys(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("space_agent_file_space_number")
                .unique()
                .col(SpaceAgentFile::SpaceId)
                .col(SpaceAgentFile::Number),
        )
        .index(
            Index::create()
                .name("space_agent_file_task_id_link_address_key")
                .unique()
                .col(SpaceAgentFile::TaskId)
                .col(SpaceAgentFile::LinkAddress),
        )
        .index(
            Index::create()
                .name("space_agent_file_tenant_id_id_key")
                .unique()
                .col(SpaceAgentFile::TenantId)
                .col(SpaceAgentFile::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_agent_file_tenant_id_space_id_fkey",
            SpaceAgentFile::Table,
            (SpaceAgentFile::TenantId, SpaceAgentFile::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_file_tenant_id_space_id_task_id_fkey",
            SpaceAgentFile::Table,
            (
                SpaceAgentFile::TenantId,
                SpaceAgentFile::SpaceId,
                SpaceAgentFile::TaskId,
            ),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::SpaceId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_file_tenant_id_recorded_for_person_id_fkey",
            SpaceAgentFile::Table,
            (
                SpaceAgentFile::TenantId,
                SpaceAgentFile::RecordedForPersonId,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn file_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_file_name_check",
            Expr::col(SpaceAgentFile::FileName)
                .is_null()
                .or(length(SpaceAgentFile::FileName).between(1, 255)),
        ))
        .check((
            "space_agent_file_summary_check",
            Expr::col(SpaceAgentFile::Summary)
                .is_null()
                .or(length(SpaceAgentFile::Summary).between(1, 500)),
        ))
        .check((
            "space_agent_file_role_check",
            Expr::col(SpaceAgentFile::LinkAddress)
                .is_null()
                .and(Expr::col(SpaceAgentFile::Role).is_not_null())
                .and(Expr::col(SpaceAgentFile::Role).is_in(["requested", "supporting"]))
                .or(
                    Expr::col(SpaceAgentFile::LinkAddress).is_not_null().and(
                        Expr::col(SpaceAgentFile::Role)
                            .is_null()
                            .or(Expr::col(SpaceAgentFile::Role)
                                .is_in(["produced", "used", "evidence"])),
                    ),
                ),
        ))
        .check((
            "space_agent_file_completed_at_size_check",
            Expr::col(SpaceAgentFile::LinkAddress)
                .is_not_null()
                .or(Expr::col(SpaceAgentFile::CompletedAt)
                    .is_null()
                    .eq(Expr::col(SpaceAgentFile::Size).is_null())),
        ))
        .check(
            Expr::col(SpaceAgentFile::RefusedAt)
                .is_null()
                .or(Expr::col(SpaceAgentFile::CompletedAt).is_null()),
        );
}

fn link_columns(table: &mut TableCreateStatement) {
    table
        .col(text_null(SpaceAgentFile::LinkAddress))
        .check((
            "space_agent_file_link_address_check",
            Expr::col(SpaceAgentFile::LinkAddress)
                .is_null()
                .or(length(SpaceAgentFile::LinkAddress).between(1, 2048)),
        ))
        .col(text_null(SpaceAgentFile::LinkSource))
        .check((
            "space_agent_file_link_source_check",
            Expr::col(SpaceAgentFile::LinkSource)
                .is_null()
                .or(length(SpaceAgentFile::LinkSource).between(1, 255)),
        ))
        .col(text_null(SpaceAgentFile::LinkSourceKind))
        .check((
            "space_agent_file_link_source_kind_check",
            Expr::col(SpaceAgentFile::LinkSourceKind)
                .is_null()
                .or(length(SpaceAgentFile::LinkSourceKind).between(1, 255)),
        ))
        .col(text_null(SpaceAgentFile::LinkTitle))
        .check((
            "space_agent_file_link_title_check",
            Expr::col(SpaceAgentFile::LinkTitle)
                .is_null()
                .or(length(SpaceAgentFile::LinkTitle).between(1, 255)),
        ))
        .col(text_null(SpaceAgentFile::LinkVersion))
        .check((
            "space_agent_file_link_version_check",
            Expr::col(SpaceAgentFile::LinkVersion)
                .is_null()
                .or(length(SpaceAgentFile::LinkVersion).between(1, 255)),
        ))
        .col(text_null(SpaceAgentFile::LinkStatus))
        .check((
            "space_agent_file_link_status_check",
            Expr::col(SpaceAgentFile::LinkStatus)
                .is_null()
                .or(length(SpaceAgentFile::LinkStatus).between(1, 255)),
        ))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::LinkStatusAt))
        .col(text_null(SpaceAgentFile::LinkAudience))
        .col(json_binary_null(SpaceAgentFile::LinkAudiencePeople));
    link_checks(table);
}

fn link_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_link_audience_check",
            Expr::col(SpaceAgentFile::LinkAudience)
                .is_null()
                .or(Expr::col(SpaceAgentFile::LinkAudience).is_in([
                    "space",
                    "org",
                    "people",
                    "restricted",
                    "unknown",
                ])),
        ))
        .check((
            "space_agent_file_link_audience_people_check",
            Expr::col(SpaceAgentFile::LinkAudience)
                .is_not_null()
                .and(Expr::col(SpaceAgentFile::LinkAudience).eq("people"))
                .eq(Expr::col(SpaceAgentFile::LinkAudiencePeople).is_not_null()),
        ))
        .check((
            "space_agent_file_kind_check",
            Expr::col(SpaceAgentFile::LinkAddress)
                .is_null()
                .and(Expr::col(SpaceAgentFile::FileName).is_not_null())
                .and(Expr::col(SpaceAgentFile::Summary).is_not_null())
                .and(Expr::col(SpaceAgentFile::StorageKey).is_not_null())
                .and(Expr::col(SpaceAgentFile::DeclaredSize).is_not_null())
                .and(Expr::col(SpaceAgentFile::ExpiresAt).is_not_null())
                .and(Expr::col(SpaceAgentFile::RecordedForPersonId).is_null())
                .and(Expr::col(SpaceAgentFile::LinkSource).is_null())
                .and(Expr::col(SpaceAgentFile::LinkSourceKind).is_null())
                .and(Expr::col(SpaceAgentFile::LinkTitle).is_null())
                .and(Expr::col(SpaceAgentFile::LinkVersion).is_null())
                .and(Expr::col(SpaceAgentFile::LinkStatus).is_null())
                .and(Expr::col(SpaceAgentFile::LinkStatusAt).is_null())
                .and(Expr::col(SpaceAgentFile::LinkAudience).is_null())
                .and(Expr::col(SpaceAgentFile::LinkAudiencePeople).is_null())
                .or(Expr::col(SpaceAgentFile::LinkAddress)
                    .is_not_null()
                    .and(Expr::col(SpaceAgentFile::FileName).is_null())
                    .and(Expr::col(SpaceAgentFile::StorageKey).is_null())
                    .and(Expr::col(SpaceAgentFile::DeclaredSize).is_null())
                    .and(Expr::col(SpaceAgentFile::ExpiresAt).is_null())
                    .and(Expr::col(SpaceAgentFile::Size).is_null())
                    .and(Expr::col(SpaceAgentFile::Text).is_null())
                    .and(Expr::col(SpaceAgentFile::CompletedAt).is_not_null())
                    .and(Expr::col(SpaceAgentFile::RefusedAt).is_null())
                    .and(Expr::col(SpaceAgentFile::Scanned).eq(false))
                    .and(Expr::col(SpaceAgentFile::RecordedForPersonId).is_not_null())),
        ));
}

fn store_columns(table: &mut TableCreateStatement) {
    let mut text_storage_key = text_null(SpaceAgentFile::TextStorageKey);
    text_storage_key.unique_key();
    table
        .col(boolean(SpaceAgentFile::Scanned).default(false))
        .col(text_storage_key)
        .col(big_integer_null(SpaceAgentFile::TextSize))
        .col(big_integer_null(SpaceAgentFile::TextLines))
        .col(big_integer_null(SpaceAgentFile::HiddenRuns))
        .col(big_integer_null(SpaceAgentFile::DeclaredSize))
        .col(big_integer(SpaceAgentFile::Received).default(0))
        .col(json_binary_null(SpaceAgentFile::Multipart))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::ExpiresAt))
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
            Expr::col(SpaceAgentFile::DeclaredSize)
                .is_null()
                .or(Expr::col(SpaceAgentFile::DeclaredSize).gte(0)),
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
            "space_agent_file_text_lines_check",
            Expr::col(SpaceAgentFile::TextLines)
                .is_null()
                .or(Expr::col(SpaceAgentFile::TextLines).gte(0)),
        ))
        .check((
            "space_agent_file_hidden_runs_check",
            Expr::col(SpaceAgentFile::HiddenRuns)
                .is_null()
                .or(Expr::col(SpaceAgentFile::HiddenRuns).gte(0)),
        ));
}

fn task_result_deliverable() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceTaskResultDeliverable::Table)
        .col(uuid(SpaceTaskResultDeliverable::Id).primary_key())
        .col(uuid(SpaceTaskResultDeliverable::TenantId))
        .col(uuid(SpaceTaskResultDeliverable::TaskResultId))
        .col(big_integer(SpaceTaskResultDeliverable::Position))
        .col(uuid_null(SpaceTaskResultDeliverable::FileId))
        .col(big_integer(SpaceTaskResultDeliverable::FileNumber))
        .col(text_null(SpaceTaskResultDeliverable::TombstoneLine))
        .col(text_null(SpaceTaskResultDeliverable::DeletedName))
        .col(text_null(SpaceTaskResultDeliverable::DeletedRole))
        .col(timestamp_with_time_zone(
            SpaceTaskResultDeliverable::CreatedAt,
        ))
        .index(
            Index::create()
                .name("space_task_result_deliverable_task_result_id_position_key")
                .unique()
                .col(SpaceTaskResultDeliverable::TaskResultId)
                .col(SpaceTaskResultDeliverable::Position),
        )
        .index(
            Index::create()
                .name("space_task_result_deliverable_task_result_id_file_number_key")
                .unique()
                .col(SpaceTaskResultDeliverable::TaskResultId)
                .col(SpaceTaskResultDeliverable::FileNumber),
        )
        .foreign_key(&mut composite_fk(
            "space_task_result_deliverable_tenant_id_task_result_id_fkey",
            SpaceTaskResultDeliverable::Table,
            (
                SpaceTaskResultDeliverable::TenantId,
                SpaceTaskResultDeliverable::TaskResultId,
            ),
            SpaceTaskResult::Table,
            (SpaceTaskResult::TenantId, SpaceTaskResult::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_task_result_deliverable_tenant_id_file_id_fkey",
            SpaceTaskResultDeliverable::Table,
            (
                SpaceTaskResultDeliverable::TenantId,
                SpaceTaskResultDeliverable::FileId,
            ),
            SpaceAgentFile::Table,
            (SpaceAgentFile::TenantId, SpaceAgentFile::Id),
        ))
        .to_owned();
    deliverable_checks(&mut table);
    table
}

fn deliverable_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_task_result_deliverable_position_check",
            Expr::col(SpaceTaskResultDeliverable::Position).gte(1),
        ))
        .check((
            "space_task_result_deliverable_file_number_check",
            Expr::col(SpaceTaskResultDeliverable::FileNumber).gte(1),
        ))
        .check((
            "space_task_result_deliverable_tombstone_line_check",
            Expr::col(SpaceTaskResultDeliverable::TombstoneLine)
                .is_null()
                .or(length(SpaceTaskResultDeliverable::TombstoneLine).between(1, 500)),
        ))
        .check((
            "space_task_result_deliverable_deleted_name_check",
            Expr::col(SpaceTaskResultDeliverable::DeletedName)
                .is_null()
                .or(length(SpaceTaskResultDeliverable::DeletedName).between(1, 2048)),
        ))
        .check((
            "space_task_result_deliverable_deleted_role_check",
            Expr::col(SpaceTaskResultDeliverable::DeletedRole)
                .is_null()
                .or(Expr::col(SpaceTaskResultDeliverable::DeletedRole).is_in([
                    "requested",
                    "supporting",
                    "link",
                ])),
        ))
        .check((
            "space_task_result_deliverable_tombstone_pair_check",
            Expr::col(SpaceTaskResultDeliverable::FileId)
                .is_null()
                .eq(Expr::col(SpaceTaskResultDeliverable::TombstoneLine).is_not_null())
                .and(
                    Expr::col(SpaceTaskResultDeliverable::FileId)
                        .is_null()
                        .eq(Expr::col(SpaceTaskResultDeliverable::DeletedName).is_not_null()),
                )
                .and(
                    Expr::col(SpaceTaskResultDeliverable::FileId)
                        .is_null()
                        .eq(Expr::col(SpaceTaskResultDeliverable::DeletedRole).is_not_null()),
                ),
        ));
}
