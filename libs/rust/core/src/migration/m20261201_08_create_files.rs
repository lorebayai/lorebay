use lorebay_types::{LINE_CEILING, LINK_CEILING};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean_null, json_binary_null, text, text_null, text_uniq,
    timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::SpaceAgentFileVersion as Version;
use super::identifiers::*;
use super::{byte_length, composite_fk, index, length};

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
        manager.create_table(agent_file_version()).await?;
        for (name, columns) in [
            (
                "space_agent_file_version_task_id_idx",
                vec![Version::TaskId],
            ),
            (
                "space_agent_file_version_file_id_idx",
                vec![Version::FileId],
            ),
            (
                "space_agent_file_version_space_id_id_idx",
                vec![Version::SpaceId, Version::Id],
            ),
            (
                "space_agent_file_version_completed_at_id_idx",
                vec![Version::CompletedAt, Version::Id],
            ),
        ] {
            manager
                .create_index(index(name, Version::Table, columns))
                .await?;
        }
        manager.create_table(task_result_deliverable()).await?;
        manager
            .create_index(index(
                "space_task_result_deliverable_file_id_idx",
                SpaceTaskResultDeliverable::Table,
                [SpaceTaskResultDeliverable::FileId],
            ))
            .await?;
        manager
            .create_index(index(
                "space_task_result_deliverable_tenant_id_file_id_idx",
                SpaceTaskResultDeliverable::Table,
                [
                    SpaceTaskResultDeliverable::TenantId,
                    SpaceTaskResultDeliverable::FileId,
                ],
            ))
            .await?;
        Ok(())
    }
}

fn agent_file() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceAgentFile::Table)
        .col(uuid(SpaceAgentFile::Id).primary_key())
        .col(uuid(SpaceAgentFile::TenantId))
        .col(uuid(SpaceAgentFile::SpaceId))
        .col(uuid(SpaceAgentFile::TaskId))
        .col(uuid_null(SpaceAgentFile::AgentId))
        .col(uuid_null(SpaceAgentFile::RecordedForPersonId))
        .col(big_integer(SpaceAgentFile::Number))
        .col(text_uniq(SpaceAgentFile::LinkToken))
        .col(text_null(SpaceAgentFile::FileName))
        .col(text_null(SpaceAgentFile::Summary))
        .col(text_null(SpaceAgentFile::Role))
        .col(big_integer_null(SpaceAgentFile::LatestVersion))
        .col(timestamp_with_time_zone(SpaceAgentFile::CreatedAt))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::CompletedAt))
        .index(
            Index::create()
                .name("space_agent_file_task_id_file_name_key")
                .unique()
                .col(SpaceAgentFile::TaskId)
                .col(SpaceAgentFile::FileName),
        )
        .to_owned();
    agent_file_keys(&mut table);
    file_checks(&mut table);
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
        .index(
            Index::create()
                .name("space_agent_file_tenant_id_space_id_task_id_id_key")
                .unique()
                .col(SpaceAgentFile::TenantId)
                .col(SpaceAgentFile::SpaceId)
                .col(SpaceAgentFile::TaskId)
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
            "space_agent_file_link_token_check",
            length(SpaceAgentFile::LinkToken).eq(8),
        ))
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
                .or(length(SpaceAgentFile::Summary).between(1, LINE_CEILING)),
        ))
        .check((
            "space_agent_file_role_check",
            Expr::col(SpaceAgentFile::LinkAddress)
                .is_null()
                .and(Expr::col(SpaceAgentFile::Role).is_in(["requested", "supporting"]))
                .or(
                    Expr::col(SpaceAgentFile::LinkAddress).is_not_null().and(
                        Expr::col(SpaceAgentFile::Role)
                            .is_null()
                            .or(Expr::col(SpaceAgentFile::Role)
                                .is_in(["produced", "used", "evidence"])),
                    ),
                ),
        ));
}

fn link_columns(table: &mut TableCreateStatement) {
    table
        .col(text_null(SpaceAgentFile::LinkAddress))
        .check((
            "space_agent_file_link_address_check",
            Expr::col(SpaceAgentFile::LinkAddress)
                .is_null()
                .or(byte_length(SpaceAgentFile::LinkAddress).between(1, LINK_CEILING)),
        ))
        .col(text_null(SpaceAgentFile::LinkSource))
        .check((
            "space_agent_file_link_source_check",
            Expr::col(SpaceAgentFile::LinkSource)
                .is_null()
                .or(length(SpaceAgentFile::LinkSource).between(1, LINE_CEILING)),
        ))
        .col(text_null(SpaceAgentFile::LinkSourceKind))
        .check((
            "space_agent_file_link_source_kind_check",
            Expr::col(SpaceAgentFile::LinkSourceKind)
                .is_null()
                .or(length(SpaceAgentFile::LinkSourceKind).between(1, LINE_CEILING)),
        ))
        .col(text_null(SpaceAgentFile::LinkTitle))
        .check((
            "space_agent_file_link_title_check",
            Expr::col(SpaceAgentFile::LinkTitle)
                .is_null()
                .or(length(SpaceAgentFile::LinkTitle).between(1, LINE_CEILING)),
        ))
        .col(text_null(SpaceAgentFile::LinkVersion))
        .check((
            "space_agent_file_link_version_check",
            Expr::col(SpaceAgentFile::LinkVersion)
                .is_null()
                .or(length(SpaceAgentFile::LinkVersion).between(1, LINE_CEILING)),
        ))
        .col(text_null(SpaceAgentFile::LinkStatus))
        .check((
            "space_agent_file_link_status_check",
            Expr::col(SpaceAgentFile::LinkStatus)
                .is_null()
                .or(length(SpaceAgentFile::LinkStatus).between(1, LINE_CEILING)),
        ))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::LinkStatusAt))
        .col(text_null(SpaceAgentFile::LinkAudience))
        .col(json_binary_null(SpaceAgentFile::LinkAudiencePeople));
    link_checks(table);
    latest_version_check(table);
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
                    .and(Expr::col(SpaceAgentFile::CompletedAt).is_not_null())
                    .and(Expr::col(SpaceAgentFile::LatestVersion).is_null())
                    .and(Expr::col(SpaceAgentFile::AgentId).is_not_null())
                    .and(Expr::col(SpaceAgentFile::RecordedForPersonId).is_not_null())),
        ));
}

fn latest_version_check(table: &mut TableCreateStatement) {
    use SpaceAgentFile as File;
    let live = Expr::col(File::CompletedAt).is_not_null();
    table.check((
        "space_agent_file_latest_version_check",
        Expr::col(File::LinkAddress).is_not_null().or(live
            .clone()
            .eq(Expr::col(File::Role).is_not_null())
            .and(live.clone().or(Expr::col(File::Summary).is_null()))
            .and(
                Expr::col(File::AgentId)
                    .is_null()
                    .or(live.clone().and(Expr::col(File::Summary).is_not_null())),
            )
            .and(live.not().or(Expr::col(File::LatestVersion).is_not_null()))
            .and(
                Expr::col(File::LatestVersion)
                    .is_null()
                    .or(Expr::col(File::LatestVersion).gte(1)),
            )),
    ));
}

fn agent_file_version() -> TableCreateStatement {
    let mut storage_key = text_null(Version::StorageKey);
    storage_key.unique_key();
    let mut table = Table::create()
        .table(Version::Table)
        .col(uuid(Version::Id).primary_key())
        .col(uuid(Version::TenantId))
        .col(uuid(Version::SpaceId))
        .col(uuid(Version::TaskId))
        .col(uuid(Version::FileId))
        .col(big_integer_null(Version::VersionNumber))
        .col(timestamp_with_time_zone_null(Version::ErasedAt))
        .col(text_null(Version::TombstoneCode))
        .col(uuid_null(Version::DeletedBy))
        .col(text_null(Version::DeleteReason))
        .col(uuid_null(Version::AgentId))
        .col(uuid_null(Version::PersonId))
        .col(uuid_null(Version::PersonSignInId))
        .col(text_null(Version::Summary))
        .col(text_null(Version::Role))
        .col(text_null(Version::Text))
        .col(storage_key)
        .col(big_integer_null(Version::Size))
        .col(text_null(Version::ContentHash))
        .col(text_null(Version::State))
        .col(timestamp_with_time_zone_null(Version::CreatedAt))
        .col(timestamp_with_time_zone_null(Version::CompletedAt))
        .col(timestamp_with_time_zone_null(Version::RefusedAt))
        .to_owned();
    version_keys(&mut table);
    store_columns(&mut table);
    version_checks(&mut table);
    table
}

fn version_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_agent_file_version_tenant_id_deleted_by_fkey",
            Version::Table,
            (Version::TenantId, Version::DeletedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .index(
            Index::create()
                .name("space_agent_file_version_file_id_version_number_key")
                .unique()
                .col(Version::FileId)
                .col(Version::VersionNumber),
        )
        .index(
            Index::create()
                .name("space_agent_file_version_tenant_id_id_key")
                .unique()
                .col(Version::TenantId)
                .col(Version::Id),
        )
        .foreign_key(
            composite_fk(
                "space_agent_file_version_parent_fkey",
                Version::Table,
                (Version::TenantId, Version::SpaceId, Version::TaskId),
                SpaceAgentFile::Table,
                (
                    SpaceAgentFile::TenantId,
                    SpaceAgentFile::SpaceId,
                    SpaceAgentFile::TaskId,
                ),
            )
            .from_col(Version::FileId)
            .to_col(SpaceAgentFile::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_agent_file_version_tenant_id_person_id_fkey",
            Version::Table,
            (Version::TenantId, Version::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn version_checks(table: &mut TableCreateStatement) {
    table.check((
        "space_agent_file_version_delete_reason_check",
        Expr::col(Version::DeleteReason)
            .is_null()
            .or(length(Version::DeleteReason).between(1, crate::TASK_REASON_MAX_CHARACTERS as u32)),
    ));
    let completed = Expr::col(Version::CompletedAt).is_not_null();
    table
        .check((
            "space_agent_file_version_completed_check",
            completed
                .clone()
                .eq(Expr::col(Version::Size).is_not_null())
                .and(
                    completed
                        .clone()
                        .eq(Expr::col(Version::ContentHash).is_not_null()),
                )
                .and(
                    Expr::col(Version::ErasedAt).is_not_null().or(completed
                        .clone()
                        .eq(Expr::col(Version::VersionNumber).is_not_null())),
                )
                .and(
                    completed
                        .clone()
                        .eq(Expr::col(Version::State).is_not_null()),
                )
                .and(Expr::col(Version::RefusedAt).is_null().or(completed.not())),
        ))
        .check(Expr::col(Version::State).is_in(["draft", "final", "superseded"]))
        .check(
            Expr::col(Version::VersionNumber)
                .is_null()
                .or(Expr::col(Version::VersionNumber).gte(1)),
        )
        .check(
            Expr::col(Version::ContentHash)
                .is_null()
                .or(length(Version::ContentHash).eq(64)),
        )
        .check(
            Expr::col(Version::Summary)
                .is_null()
                .or(length(Version::Summary).between(1, LINE_CEILING)),
        )
        .check(
            Expr::col(Version::Role)
                .is_null()
                .or(Expr::col(Version::Role).is_in(["requested", "supporting"])),
        )
        .check((
            "space_agent_file_version_erased_check",
            erased_version_check(),
        ));
}

fn erased_version_check() -> Condition {
    use Version::*;
    let required = [
        PersonId,
        Role,
        StorageKey,
        DeclaredSize,
        Received,
        Scanned,
        ExpiresAt,
        CreatedAt,
    ];
    let optional = [
        AgentId,
        PersonSignInId,
        Summary,
        Text,
        Size,
        ContentHash,
        State,
        TextStorageKey,
        TextSize,
        TextLines,
        HiddenRuns,
        Multipart,
        CompletedAt,
        RefusedAt,
        EndCode,
        EndValues,
    ];
    let live = required.iter().fold(
        Condition::all()
            .add(Expr::col(ErasedAt).is_null())
            .add(Expr::col(TombstoneCode).is_null())
            .add(Expr::col(DeletedBy).is_null())
            .add(Expr::col(DeleteReason).is_null())
            .add(version_author_check()),
        |condition, column| condition.add(Expr::col(*column).is_not_null()),
    );
    let erased = required.iter().chain(&optional).fold(
        Condition::all()
            .add(Expr::col(ErasedAt).is_not_null())
            .add(Expr::col(VersionNumber).is_not_null())
            .add(Expr::col(TombstoneCode).is_not_null())
            .add(Expr::col(TombstoneCode).is_in([
                "file_gone.deleted",
                "file_gone.erased",
                "file_gone.removed",
            ])),
        |condition, column| condition.add(Expr::col(*column).is_null()),
    );
    Condition::any()
        .add(live)
        .add(erased.add(deleted_version_check()))
}

fn version_author_check() -> Expr {
    use Version::*;
    Expr::col(AgentId)
        .is_not_null()
        .eq(Expr::col(PersonSignInId).is_null())
        .and(
            Expr::col(AgentId)
                .is_null()
                .or(Expr::col(Summary).is_not_null()),
        )
}

fn deleted_version_check() -> Condition {
    use Version::*;
    Condition::any()
        .add(
            Condition::all()
                .add(Expr::col(DeletedBy).is_null())
                .add(Expr::col(DeleteReason).is_null()),
        )
        .add(
            Condition::all()
                .add(Expr::col(TombstoneCode).eq("file_gone.deleted"))
                .add(Expr::col(DeletedBy).is_not_null())
                .add(Expr::col(DeleteReason).is_not_null()),
        )
}

fn store_columns(table: &mut TableCreateStatement) {
    let mut text_storage_key = text_null(Version::TextStorageKey);
    text_storage_key.unique_key();
    table
        .col(boolean_null(Version::Scanned))
        .col(text_storage_key)
        .col(big_integer_null(Version::TextSize))
        .col(big_integer_null(Version::TextLines))
        .col(big_integer_null(Version::HiddenRuns))
        .col(big_integer_null(Version::DeclaredSize))
        .col(big_integer_null(Version::Received))
        .col(json_binary_null(Version::Multipart))
        .col(timestamp_with_time_zone_null(Version::ExpiresAt))
        .col(text_null(Version::EndCode))
        .col(json_binary_null(Version::EndValues))
        .check((
            "space_agent_file_version_end_values_check",
            Expr::col(Version::EndValues)
                .is_null()
                .or(Expr::col(Version::EndCode).is_not_null()),
        ))
        .check((
            "space_agent_file_version_end_code_check",
            Expr::col(Version::EndCode)
                .is_null()
                .or(Expr::col(Version::EndCode).is_in([
                    "file.larger_than_declared",
                    "file.store_ended",
                    "file.secret_found",
                    "file.scan_unfinished",
                ])),
        ))
        .check((
            "space_agent_file_version_end_code_refused_at_check",
            Expr::col(Version::EndCode)
                .is_null()
                .or(Expr::col(Version::RefusedAt).is_not_null()),
        ))
        .check((
            "space_agent_file_version_received_check",
            Expr::col(Version::Received).gte(0),
        ))
        .check((
            "space_agent_file_version_declared_size_check",
            Expr::col(Version::DeclaredSize)
                .is_null()
                .or(Expr::col(Version::DeclaredSize).gte(0)),
        ));
    text_checks(table);
}

fn text_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_version_text_columns_check",
            Expr::col(Version::TextStorageKey)
                .is_null()
                .eq(Expr::col(Version::TextSize).is_null())
                .and(
                    Expr::col(Version::TextStorageKey)
                        .is_null()
                        .eq(Expr::col(Version::HiddenRuns).is_null()),
                ),
        ))
        .check((
            "space_agent_file_version_text_state_check",
            Expr::col(Version::TextStorageKey)
                .is_not_null()
                .eq(Expr::col(Version::CompletedAt)
                    .is_not_null()
                    .and(Expr::col(Version::Scanned).eq(true))),
        ))
        .check((
            "space_agent_file_version_text_size_check",
            Expr::col(Version::TextSize)
                .is_null()
                .or(Expr::col(Version::TextSize).gte(0)),
        ))
        .check((
            "space_agent_file_version_text_lines_check",
            Expr::col(Version::TextLines)
                .is_null()
                .or(Expr::col(Version::TextLines).gte(0)),
        ))
        .check((
            "space_agent_file_version_hidden_runs_check",
            Expr::col(Version::HiddenRuns)
                .is_null()
                .or(Expr::col(Version::HiddenRuns).gte(0)),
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
        .col(big_integer_null(
            SpaceTaskResultDeliverable::FileVersionNumber,
        ))
        .col(text_null(SpaceTaskResultDeliverable::TombstoneCode))
        .col(json_binary_null(
            SpaceTaskResultDeliverable::TombstoneValues,
        ))
        .col(text_null(SpaceTaskResultDeliverable::DeletedName))
        .col(text(SpaceTaskResultDeliverable::Role))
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
            "space_task_result_deliverable_tombstone_code_check",
            Expr::col(SpaceTaskResultDeliverable::TombstoneCode)
                .is_null()
                .or(Expr::col(SpaceTaskResultDeliverable::TombstoneCode).is_in([
                    "file_gone.deleted",
                    "file_gone.erased",
                    "file_gone.removed",
                ])),
        ))
        .check((
            "space_task_result_deliverable_tombstone_values_check",
            Expr::col(SpaceTaskResultDeliverable::TombstoneValues)
                .is_null()
                .or(Expr::col(SpaceTaskResultDeliverable::TombstoneCode).is_not_null()),
        ))
        .check((
            "space_task_result_deliverable_deleted_name_check",
            Expr::col(SpaceTaskResultDeliverable::DeletedName)
                .is_null()
                .or(byte_length(SpaceTaskResultDeliverable::DeletedName).between(1, LINK_CEILING)),
        ))
        .check(Expr::col(SpaceTaskResultDeliverable::Role).is_in([
            "requested",
            "supporting",
            "link",
        ]))
        .check(
            Expr::col(SpaceTaskResultDeliverable::FileVersionNumber)
                .is_null()
                .or(Expr::col(SpaceTaskResultDeliverable::FileVersionNumber).gte(1)),
        )
        .check((
            "space_task_result_deliverable_tombstone_pair_check",
            Expr::col(SpaceTaskResultDeliverable::FileId)
                .is_null()
                .eq(Expr::col(SpaceTaskResultDeliverable::TombstoneCode).is_not_null())
                .and(
                    Expr::col(SpaceTaskResultDeliverable::DeletedName)
                        .is_null()
                        .or(Expr::col(SpaceTaskResultDeliverable::FileId).is_null()),
                ),
        ));
}
