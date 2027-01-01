use lorebay_types::{LINE_CEILING, LINK_CEILING, TEXT_CEILING};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, boolean_null, double_null, json_binary_null, text,
    text_null, text_uniq, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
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
        create_agent_file_indexes(manager).await?;
        manager.create_table(agent_file_report()).await?;
        manager
            .create_index(index(
                "space_agent_file_report_tenant_id_space_id_file_id_idx",
                SpaceAgentFileReport::Table,
                vec![
                    SpaceAgentFileReport::TenantId,
                    SpaceAgentFileReport::SpaceId,
                    SpaceAgentFileReport::FileId,
                ],
            ))
            .await?;
        manager.create_table(agent_file_version()).await?;
        create_version_indexes(manager).await?;
        manager.create_table(task_result_deliverable()).await?;
        create_deliverable_indexes(manager).await?;
        manager.create_table(finding()).await?;
        create_finding_indexes(manager).await?;
        Ok(())
    }
}

async fn create_agent_file_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for (name, columns) in [
        ("space_agent_file_task", vec![SpaceAgentFile::TaskId]),
        (
            "space_agent_file_tenant_id_goal_id_idx",
            vec![SpaceAgentFile::TenantId, SpaceAgentFile::GoalId],
        ),
        (
            "space_agent_file_tenant_id_check_id_idx",
            vec![SpaceAgentFile::TenantId, SpaceAgentFile::CheckId],
        ),
    ] {
        manager
            .create_index(index(name, SpaceAgentFile::Table, columns))
            .await?;
    }
    manager
        .create_index(
            Index::create()
                .name("space_agent_file_task_id_file_name_key")
                .table(SpaceAgentFile::Table)
                .unique()
                .col(SpaceAgentFile::TaskId)
                .col(SpaceAgentFile::FileName)
                .and_where(Expr::col(SpaceAgentFile::Capture).eq(false))
                .to_owned(),
        )
        .await?;
    manager
        .create_index(
            Index::create()
                .name("space_agent_file_link_capture_version_id_key")
                .table(SpaceAgentFile::Table)
                .unique()
                .col(SpaceAgentFile::LinkCaptureVersionId)
                .and_where(Expr::col(SpaceAgentFile::LinkCaptureVersionId).is_not_null())
                .to_owned(),
        )
        .await?;
    Ok(())
}

async fn create_version_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for (name, columns) in [
        (
            "space_agent_file_version_task_id_idx",
            vec![Version::TaskId],
        ),
        (
            "space_agent_file_version_tenant_id_goal_id_idx",
            vec![Version::TenantId, Version::GoalId],
        ),
        (
            "space_agent_file_version_knowledge_idx",
            vec![Version::TenantId, Version::KnowledgeId],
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
    manager
        .create_index(
            Index::create()
                .name("space_agent_file_version_unindexed_text_idx")
                .table(Version::Table)
                .col(Version::Id)
                .and_where(Expr::col(Version::TextStorageKey).is_not_null())
                .and_where(Expr::col(Version::TextIndexedAt).is_null())
                .and_where(Expr::col(Version::TaskId).is_not_null())
                .and_where(
                    Expr::col(Version::TextLines)
                        .is_not_null()
                        .or(Expr::col(Version::TextVisibilityVerified).eq(true)),
                )
                .to_owned(),
        )
        .await
}

async fn create_deliverable_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for (name, columns) in [
        (
            "space_task_result_deliverable_file_id_idx",
            vec![SpaceTaskResultDeliverable::FileId],
        ),
        (
            "space_task_result_deliverable_tenant_id_file_id_idx",
            vec![
                SpaceTaskResultDeliverable::TenantId,
                SpaceTaskResultDeliverable::FileId,
            ],
        ),
    ] {
        manager
            .create_index(index(name, SpaceTaskResultDeliverable::Table, columns))
            .await?;
    }
    Ok(())
}

async fn create_finding_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for (name, columns) in [
        (
            "space_goal_finding_goal_id_idx",
            vec![SpaceGoalFinding::GoalId],
        ),
        (
            "space_goal_finding_tenant_id_goal_id_idx",
            vec![SpaceGoalFinding::TenantId, SpaceGoalFinding::GoalId],
        ),
        (
            "space_goal_finding_round_id_idx",
            vec![SpaceGoalFinding::RoundId],
        ),
        (
            "space_goal_finding_tenant_id_evidence_file_id_idx",
            vec![SpaceGoalFinding::TenantId, SpaceGoalFinding::EvidenceFileId],
        ),
        (
            "space_goal_finding_tenant_id_evidence_version_id_idx",
            vec![
                SpaceGoalFinding::TenantId,
                SpaceGoalFinding::EvidenceVersionId,
            ],
        ),
    ] {
        manager
            .create_index(index(name, SpaceGoalFinding::Table, columns))
            .await?;
    }
    Ok(())
}

fn agent_file() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceAgentFile::Table)
        .col(uuid(SpaceAgentFile::Id).primary_key())
        .col(uuid(SpaceAgentFile::TenantId))
        .col(uuid(SpaceAgentFile::SpaceId))
        .col(uuid_null(SpaceAgentFile::TaskId))
        .col(uuid_null(SpaceAgentFile::GoalId))
        .col(uuid_null(SpaceAgentFile::CheckId))
        .col(text_null(SpaceAgentFile::CheckName))
        .col(uuid_null(SpaceAgentFile::KnowledgeId))
        .col(text_null(SpaceAgentFile::KnowledgeName))
        .col(text_null(SpaceAgentFile::KnowledgeReservedName))
        .col(uuid_null(SpaceAgentFile::ProposalId))
        .col(text_null(SpaceAgentFile::ProposalName))
        .col(uuid_null(SpaceAgentFile::AgentId))
        .col(uuid_null(SpaceAgentFile::RecordedForPersonId))
        .col(big_integer(SpaceAgentFile::Number))
        .col(text_uniq(SpaceAgentFile::LinkToken))
        .col(text_null(SpaceAgentFile::FileName))
        .col(boolean(SpaceAgentFile::Capture).default(false))
        .col(text_null(SpaceAgentFile::Summary))
        .col(text_null(SpaceAgentFile::Role))
        .col(big_integer_null(SpaceAgentFile::LatestVersion))
        .col(timestamp_with_time_zone(SpaceAgentFile::CreatedAt))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::CompletedAt))
        .to_owned();
    agent_file_keys(&mut table);
    file_checks(&mut table);
    link_columns(&mut table);
    table
}

fn agent_file_keys(table: &mut TableCreateStatement) {
    agent_file_indexes(table);
    agent_file_fks(table);
    knowledge_file_keys(table);
}

fn knowledge_file_keys(table: &mut TableCreateStatement) {
    use SpaceAgentFile as File;
    table
        .index(
            Index::create()
                .name("space_agent_file_knowledge_parent_key")
                .unique()
                .col(File::TenantId)
                .col(File::SpaceId)
                .col(File::KnowledgeId)
                .col(File::Id),
        )
        .index(
            Index::create()
                .name("space_agent_file_knowledge_reserved_name_key")
                .unique()
                .col(File::TenantId)
                .col(File::KnowledgeId)
                .col(File::KnowledgeReservedName),
        )
        .index(
            Index::create()
                .name("space_agent_file_proposal_name_key")
                .unique()
                .col(File::TenantId)
                .col(File::ProposalId)
                .col(File::ProposalName),
        )
        .foreign_key(&mut composite_fk(
            "space_agent_file_knowledge_fkey",
            File::Table,
            (File::TenantId, File::SpaceId, File::KnowledgeId),
            SpaceKnowledge::Table,
            (
                SpaceKnowledge::TenantId,
                SpaceKnowledge::SpaceId,
                SpaceKnowledge::Id,
            ),
        ))
        .foreign_key(
            composite_fk(
                "space_agent_file_proposal_fkey",
                File::Table,
                (File::TenantId, File::SpaceId, File::KnowledgeId),
                SpaceKnowledgeProposal::Table,
                (
                    SpaceKnowledgeProposal::TenantId,
                    SpaceKnowledgeProposal::SpaceId,
                    SpaceKnowledgeProposal::KnowledgeId,
                ),
            )
            .from_col(File::ProposalId)
            .to_col(SpaceKnowledgeProposal::Id),
        );
}

fn agent_file_indexes(table: &mut TableCreateStatement) {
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
        .index(
            Index::create()
                .name("space_agent_file_tenant_id_space_id_goal_id_id_key")
                .unique()
                .col(SpaceAgentFile::TenantId)
                .col(SpaceAgentFile::SpaceId)
                .col(SpaceAgentFile::GoalId)
                .col(SpaceAgentFile::Id),
        )
        .index(
            Index::create()
                .name("space_agent_file_check_id_check_name_key")
                .unique()
                .col(SpaceAgentFile::TenantId)
                .col(SpaceAgentFile::CheckId)
                .col(SpaceAgentFile::CheckName),
        );
}

fn agent_file_fks(table: &mut TableCreateStatement) {
    table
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
            "space_agent_file_tenant_id_space_id_goal_id_fkey",
            SpaceAgentFile::Table,
            (
                SpaceAgentFile::TenantId,
                SpaceAgentFile::SpaceId,
                SpaceAgentFile::GoalId,
            ),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_file_tenant_id_goal_id_check_id_fkey",
            SpaceAgentFile::Table,
            (
                SpaceAgentFile::TenantId,
                SpaceAgentFile::GoalId,
                SpaceAgentFile::CheckId,
            ),
            SpaceGoalCheck::Table,
            (
                SpaceGoalCheck::TenantId,
                SpaceGoalCheck::GoalId,
                SpaceGoalCheck::Id,
            ),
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
            "space_agent_file_check_name_check",
            Expr::col(SpaceAgentFile::CheckName)
                .is_null()
                .or(length(SpaceAgentFile::CheckName).between(1, 255)),
        ))
        .check((
            "space_agent_file_summary_check",
            Expr::col(SpaceAgentFile::Summary)
                .is_null()
                .or(length(SpaceAgentFile::Summary).between(1, LINE_CEILING)),
        ));
    record_and_role_checks(table);
    knowledge_file_checks(table);
}

fn knowledge_file_checks(table: &mut TableCreateStatement) {
    use SpaceAgentFile as File;
    table
        .check((
            "space_agent_file_knowledge_name_check",
            Expr::col(File::KnowledgeName)
                .is_null()
                .or(Expr::col(File::KnowledgeReservedName)
                    .is_not_null()
                    .and(Expr::col(File::KnowledgeName).equals(File::KnowledgeReservedName))),
        ))
        .check((
            "space_agent_file_knowledge_reserved_name_check",
            Expr::col(File::KnowledgeReservedName)
                .is_null()
                .or(Expr::col(File::KnowledgeId)
                    .is_not_null()
                    .and(length(File::KnowledgeReservedName).between(1, 255))),
        ))
        .check((
            "space_agent_file_proposal_name_check",
            Expr::col(File::ProposalName)
                .is_null()
                .eq(Expr::col(File::ProposalId).is_null())
                .and(
                    Expr::col(File::ProposalName)
                        .is_null()
                        .or(Expr::col(File::KnowledgeId)
                            .is_not_null()
                            .and(length(File::ProposalName).between(1, 255))),
                ),
        ));
}

fn one_file_parent(
    task: impl IntoColumnRef,
    goal: impl IntoColumnRef,
    entry: impl IntoColumnRef,
) -> Expr {
    let task = Expr::col(task).is_not_null();
    let goal = Expr::col(goal).is_not_null();
    let entry = Expr::col(entry).is_not_null();
    task.clone()
        .ne(goal.clone())
        .and(entry.clone().not())
        .or(entry.and(task.not()).and(goal.not()))
}

fn record_and_role_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_record_check",
            one_file_parent(
                SpaceAgentFile::TaskId,
                SpaceAgentFile::GoalId,
                SpaceAgentFile::KnowledgeId,
            )
            .and(
                Expr::col(SpaceAgentFile::CheckId)
                    .is_not_null()
                    .eq(Expr::col(SpaceAgentFile::GoalId).is_not_null()),
            )
            .and(
                Expr::col(SpaceAgentFile::CheckName)
                    .is_null()
                    .or(Expr::col(SpaceAgentFile::CheckId).is_not_null()),
            )
            .and(
                Expr::col(SpaceAgentFile::LinkAddress)
                    .is_null()
                    .or(Expr::col(SpaceAgentFile::TaskId).is_not_null()),
            )
            .and(
                Expr::col(SpaceAgentFile::AgentId)
                    .is_null()
                    .or(Expr::col(SpaceAgentFile::TaskId).is_not_null()),
            ),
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
        .col(json_binary_null(SpaceAgentFile::LinkAudiencePeople))
        .col(uuid_null(SpaceAgentFile::LinkCaptureVersionId))
        .col(timestamp_with_time_zone_null(SpaceAgentFile::LinkCaptureAt));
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
            "space_agent_file_link_capture_check",
            Expr::col(SpaceAgentFile::LinkCaptureVersionId)
                .is_null()
                .eq(Expr::col(SpaceAgentFile::LinkCaptureAt).is_null()),
        ))
        .check((
            "space_agent_file_capture_check",
            Expr::col(SpaceAgentFile::Capture)
                .eq(false)
                .or(Expr::col(SpaceAgentFile::TaskId)
                    .is_not_null()
                    .and(Expr::col(SpaceAgentFile::LinkAddress).is_null())),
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
                .and(Expr::col(SpaceAgentFile::LinkCaptureVersionId).is_null())
                .and(Expr::col(SpaceAgentFile::LinkCaptureAt).is_null())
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
        .col(uuid_null(Version::TaskId))
        .col(uuid_null(Version::GoalId))
        .col(uuid_null(Version::KnowledgeId))
        .col(uuid(Version::FileId))
        .col(big_integer_null(Version::VersionNumber))
        .col(timestamp_with_time_zone_null(Version::ErasedAt))
        .col(text_null(Version::TombstoneCode))
        .col(uuid_null(Version::DeletedBy))
        .col(text_null(Version::DeleteReason))
        .col(uuid_null(Version::RemovedBy))
        .col(uuid_null(Version::AgentId))
        .col(uuid_null(Version::PersonId))
        .col(uuid_null(Version::PersonSignInId))
        .col(json_binary_null(Version::AttachCall))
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
    version_knowledge_keys(&mut table);
    store_columns(&mut table);
    table
        .col(big_integer_null(Version::RestoredFrom))
        .col(uuid_null(Version::RestoredAgentId))
        .check((
            "space_agent_file_version_restore_check",
            restored_version_check(),
        ));
    version_checks(&mut table);
    table
}

fn version_keys(table: &mut TableCreateStatement) {
    table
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
        .foreign_key(
            composite_fk(
                "space_agent_file_version_goal_parent_fkey",
                Version::Table,
                (Version::TenantId, Version::SpaceId, Version::GoalId),
                SpaceAgentFile::Table,
                (
                    SpaceAgentFile::TenantId,
                    SpaceAgentFile::SpaceId,
                    SpaceAgentFile::GoalId,
                ),
            )
            .from_col(Version::FileId)
            .to_col(SpaceAgentFile::Id),
        );
    version_actor_keys(table);
}

fn version_actor_keys(table: &mut TableCreateStatement) {
    for (fk_name, col) in [
        (
            "space_agent_file_version_tenant_id_deleted_by_fkey",
            Version::DeletedBy,
        ),
        (
            "space_agent_file_version_tenant_id_person_id_fkey",
            Version::PersonId,
        ),
        (
            "space_agent_file_version_tenant_id_removed_by_fkey",
            Version::RemovedBy,
        ),
    ] {
        table.foreign_key(&mut composite_fk(
            fk_name,
            Version::Table,
            (Version::TenantId, col),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
    }
}

fn version_knowledge_keys(table: &mut TableCreateStatement) {
    use SpaceAgentFile as File;
    table
        .foreign_key(&mut composite_fk(
            "space_agent_file_version_knowledge_fkey",
            Version::Table,
            (Version::TenantId, Version::SpaceId, Version::KnowledgeId),
            SpaceKnowledge::Table,
            (
                SpaceKnowledge::TenantId,
                SpaceKnowledge::SpaceId,
                SpaceKnowledge::Id,
            ),
        ))
        .foreign_key(
            composite_fk(
                "space_agent_file_version_knowledge_parent_fkey",
                Version::Table,
                (Version::TenantId, Version::SpaceId, Version::KnowledgeId),
                File::Table,
                (File::TenantId, File::SpaceId, File::KnowledgeId),
            )
            .from_col(Version::FileId)
            .to_col(File::Id),
        );
}

fn version_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_version_delete_reason_check",
            Expr::col(Version::DeleteReason)
                .is_null()
                .or(length(Version::DeleteReason).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_agent_file_version_completed_check",
            version_completed_check(),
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
            "space_agent_file_version_record_check",
            one_file_parent(Version::TaskId, Version::GoalId, Version::KnowledgeId),
        ))
        .check((
            "space_agent_file_version_erased_check",
            erased_version_check(),
        ));
}

fn version_completed_check() -> SimpleExpr {
    let completed = Expr::col(Version::CompletedAt).is_not_null();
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
        .and(Expr::col(Version::RefusedAt).is_null().or(completed.not()))
}

fn restored_version_check() -> Condition {
    use Version::*;
    Condition::any()
        .add(
            Condition::all()
                .add(Expr::col(RestoredFrom).is_null())
                .add(Expr::col(RestoredAgentId).is_null()),
        )
        .add(
            Condition::all()
                .add(Expr::col(RestoredFrom).is_not_null())
                .add(Expr::col(RestoredFrom).gte(1))
                .add(Expr::col(AgentId).is_null())
                .add(
                    Condition::any()
                        .add(Expr::col(VersionNumber).is_null())
                        .add(
                            Condition::all()
                                .add(Expr::col(RestoredFrom).lt(Expr::col(VersionNumber)))
                                .add(Expr::col(State).is_not_null())
                                .add(Expr::col(State).eq("final")),
                        ),
                ),
        )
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
        ChosenName,
        PersonSignInId,
        Summary,
        Text,
        Size,
        ContentHash,
        State,
        TextStorageKey,
        TextIndexedAt,
        TextVisibilityVerified,
        TextSize,
        TextLines,
        HiddenRuns,
        Multipart,
        CompletedAt,
        RefusedAt,
        EndCode,
        EndValues,
        AttachCall,
        RestoredFrom,
        RestoredAgentId,
    ];
    let live = required.iter().fold(
        Condition::all()
            .add(Expr::col(ErasedAt).is_null())
            .add(Expr::col(TombstoneCode).is_null())
            .add(Expr::col(DeletedBy).is_null())
            .add(Expr::col(DeleteReason).is_null())
            .add(Expr::col(RemovedBy).is_null())
            .add(version_author_check()),
        |condition, column| condition.add(Expr::col(*column).is_not_null()),
    );
    Condition::any()
        .add(live)
        .add(erased_version_row(&required, &optional).add(deleted_version_check()))
}

fn erased_version_row(required: &[Version], optional: &[Version]) -> Condition {
    use Version::*;
    required.iter().chain(optional).fold(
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
    )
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
        .col(text_null(Version::ChosenName))
        .col(boolean_null(Version::Scanned))
        .col(text_storage_key)
        .col(timestamp_with_time_zone_null(Version::TextIndexedAt))
        .col(boolean_null(Version::TextVisibilityVerified))
        .col(big_integer_null(Version::TextSize))
        .col(big_integer_null(Version::TextLines))
        .col(big_integer_null(Version::HiddenRuns))
        .col(big_integer_null(Version::DeclaredSize))
        .col(big_integer_null(Version::Received))
        .col(json_binary_null(Version::Multipart))
        .col(timestamp_with_time_zone_null(Version::ExpiresAt))
        .col(text_null(Version::EndCode))
        .col(json_binary_null(Version::EndValues));
    store_end_checks(table);
    table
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

fn store_end_checks(table: &mut TableCreateStatement) {
    table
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
                    "goal.check_changed",
                    "goal.check_wording_removed",
                    "goal.state_invalid",
                    "knowledge.entry_removed",
                    "knowledge.path_taken",
                    "knowledge.rules_limit_reached",
                    "knowledge.version_changed",
                    "validation.failed",
                    "access.role_not_allowed",
                    "space.archived",
                    "space.held",
                    "not_found.generic",
                ])),
        ))
        .check((
            "space_agent_file_version_end_code_refused_at_check",
            Expr::col(Version::EndCode)
                .is_null()
                .or(Expr::col(Version::RefusedAt).is_not_null()),
        ));
}

fn text_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_agent_file_version_chosen_name_check",
            Expr::col(Version::ChosenName)
                .is_null()
                .or(length(Version::ChosenName).between(1, 255)),
        ))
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

fn finding() -> TableCreateStatement {
    use SpaceGoalFinding::*;
    use sea_orm_migration::prelude::Table as TableBuilder;
    let mut table = TableBuilder::create()
        .table(Table)
        .col(uuid(Id).primary_key())
        .col(uuid(TenantId))
        .col(uuid(GoalId))
        .col(uuid(CheckId))
        .col(big_integer(Number))
        .col(big_integer(WordingVersion))
        .col(uuid(PersonId))
        .col(uuid_null(AgentId))
        .col(uuid_null(EvidenceAgentId))
        .col(uuid_null(TokenId))
        .col(text_null(TokenName))
        .col(uuid_null(EvidenceTokenId))
        .col(text_null(EvidenceTokenName))
        .col(uuid_null(EvidenceTokenPersonId))
        .col(uuid_null(EvidenceVersionId))
        .col(boolean(Independent))
        .col(boolean(SetsState))
        .col(text(Verdict))
        .col(double_null(ReadingValue))
        .col(text_null(ReadingUnit))
        .col(text_null(EvidenceLink))
        .col(text_null(EvidenceNote))
        .col(uuid_null(EvidenceFileId))
        .col(text(State))
        // No foreign key: the space purge deletes in batches that may split a finding from its setter.
        .col(uuid_null(StateFindingId))
        .col(big_integer(Failures))
        .col(timestamp_with_time_zone_null(FailingSince))
        .col(uuid_null(RoundId))
        .col(timestamp_with_time_zone(CreatedAt))
        .to_owned();
    finding_constraints(&mut table);
    finding_checks(&mut table);
    table
}

fn finding_constraints(table: &mut TableCreateStatement) {
    use SpaceGoalFinding::*;
    table
        .index(
            Index::create()
                .name("space_goal_finding_check_id_number_key")
                .unique()
                .col(CheckId)
                .col(Number),
        )
        .foreign_key(&mut composite_fk(
            "space_goal_finding_tenant_id_goal_id_fkey",
            SpaceGoalFinding::Table,
            (TenantId, GoalId),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_finding_tenant_id_check_id_fkey",
            SpaceGoalFinding::Table,
            (TenantId, CheckId),
            SpaceGoalCheck::Table,
            (SpaceGoalCheck::TenantId, SpaceGoalCheck::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_finding_tenant_id_person_id_fkey",
            SpaceGoalFinding::Table,
            (TenantId, PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_finding_tenant_id_round_id_fkey",
            SpaceGoalFinding::Table,
            (TenantId, RoundId),
            SpaceGoalRound::Table,
            (SpaceGoalRound::TenantId, SpaceGoalRound::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_finding_tenant_id_evidence_file_id_fkey",
            SpaceGoalFinding::Table,
            (TenantId, EvidenceFileId),
            SpaceAgentFile::Table,
            (SpaceAgentFile::TenantId, SpaceAgentFile::Id),
        ));
}

fn finding_checks(table: &mut TableCreateStatement) {
    use SpaceGoalFinding::*;
    table.check((
        "space_goal_finding_evidence_agent_check",
        Cond::any().add(Expr::col(EvidenceAgentId).is_null()).add(
            Cond::all()
                .add(Expr::col(AgentId).is_null())
                .add(Expr::col(TokenId).is_null()),
        ),
    ));
    finding_token_checks(table);
    table
        .check((
            "space_goal_finding_verdict_check",
            Expr::col(Verdict).is_in(["passed", "failed"]),
        ))
        .check((
            "space_goal_finding_state_check",
            Expr::col(State).is_in(["claimed_pass", "failed", "not_checked", "passed"]),
        ))
        .check((
            "space_goal_finding_reading_check",
            Expr::col(ReadingValue)
                .is_null()
                .eq(Expr::col(ReadingUnit).is_null()),
        ))
        .check((
            "space_goal_finding_reading_unit_check",
            length(ReadingUnit).between(1, LINE_CEILING),
        ))
        .check((
            "space_goal_finding_evidence_link_check",
            byte_length(EvidenceLink).between(1, LINK_CEILING),
        ))
        .check((
            "space_goal_finding_evidence_note_check",
            length(EvidenceNote).between(1, TEXT_CEILING),
        ));
}

fn finding_token_checks(table: &mut TableCreateStatement) {
    use SpaceGoalFinding::*;
    table.check((
        "space_goal_finding_token_check",
        Cond::all()
            .add(
                Expr::col(TokenId)
                    .is_null()
                    .eq(Expr::col(TokenName).is_null()),
            )
            .add(
                Cond::any()
                    .add(Expr::col(TokenId).is_null())
                    .add(Expr::col(AgentId).is_null()),
            ),
    ));
    table.check((
        "space_goal_finding_evidence_token_check",
        Cond::all()
            .add(
                Expr::col(EvidenceTokenId)
                    .is_null()
                    .eq(Expr::col(EvidenceTokenName).is_null()),
            )
            .add(
                Expr::col(EvidenceTokenId)
                    .is_null()
                    .eq(Expr::col(EvidenceTokenPersonId).is_null()),
            )
            .add(
                Cond::any().add(Expr::col(EvidenceTokenId).is_null()).add(
                    Cond::all()
                        .add(Expr::col(EvidenceAgentId).is_null())
                        .add(Expr::col(AgentId).is_null())
                        .add(Expr::col(TokenId).is_null()),
                ),
            ),
    ));
}

fn agent_file_report() -> TableCreateStatement {
    Table::create()
        .table(SpaceAgentFileReport::Table)
        .col(uuid(SpaceAgentFileReport::Id).primary_key())
        .col(uuid(SpaceAgentFileReport::TenantId))
        .col(uuid(SpaceAgentFileReport::SpaceId))
        .col(uuid(SpaceAgentFileReport::FileId))
        .col(uuid(SpaceAgentFileReport::PersonId))
        .col(timestamp_with_time_zone(SpaceAgentFileReport::CreatedAt))
        .index(
            Index::create()
                .name("space_agent_file_report_tenant_id_file_id_person_id_key")
                .unique()
                .col(SpaceAgentFileReport::TenantId)
                .col(SpaceAgentFileReport::FileId)
                .col(SpaceAgentFileReport::PersonId),
        )
        .foreign_key(&mut composite_fk(
            "space_agent_file_report_tenant_id_space_id_fkey",
            SpaceAgentFileReport::Table,
            (
                SpaceAgentFileReport::TenantId,
                SpaceAgentFileReport::SpaceId,
            ),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_file_report_tenant_id_file_id_fkey",
            SpaceAgentFileReport::Table,
            (SpaceAgentFileReport::TenantId, SpaceAgentFileReport::FileId),
            SpaceAgentFile::Table,
            (SpaceAgentFile::TenantId, SpaceAgentFile::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_file_report_tenant_id_person_id_fkey",
            SpaceAgentFileReport::Table,
            (
                SpaceAgentFileReport::TenantId,
                SpaceAgentFileReport::PersonId,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}
