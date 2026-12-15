use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::*;
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(person_request()).await?;
        manager.create_table(knowledge_proposal()).await?;
        manager.create_table(agent_approval()).await?;
        manager.create_table(assignment()).await?;
        manager.create_table(rotation()).await?;
        manager.create_table(knowledge_version()).await?;
        manager
            .create_index(index(
                "space_person_request_space_status",
                SpacePersonRequest::Table,
                [
                    SpacePersonRequest::SpaceId,
                    SpacePersonRequest::Status,
                    SpacePersonRequest::CreatedAt,
                ],
            ))
            .await?;
        for definition in [
            index(
                "space_knowledge_proposal_request",
                SpaceKnowledgeProposal::Table,
                [SpaceKnowledgeProposal::RequestId],
            ),
            index(
                "space_request_assignment_request",
                SpaceRequestAssignment::Table,
                [SpaceRequestAssignment::RequestId],
            ),
            index(
                "space_person_request_asking_agent",
                SpacePersonRequest::Table,
                [
                    SpacePersonRequest::RequestedBy,
                    SpacePersonRequest::RequesterAgentId,
                ],
            ),
        ] {
            manager.create_index(definition).await?;
        }
        Ok(())
    }
}

fn person_request() -> TableCreateStatement {
    Table::create()
        .table(SpacePersonRequest::Table)
        .col(uuid(SpacePersonRequest::Id).primary_key())
        .col(uuid(SpacePersonRequest::SpaceId))
        .col(big_integer(SpacePersonRequest::Number))
        .col(uuid(SpacePersonRequest::RequestedBy))
        .col(uuid_null(SpacePersonRequest::RequesterAgentId))
        .col(uuid_null(SpacePersonRequest::FromTaskId))
        .col(uuid_null(SpacePersonRequest::OpenTaskId))
        .col(uuid_null(SpacePersonRequest::WaitsOn))
        .col(text(SpacePersonRequest::Status))
        .col(text(SpacePersonRequest::Kind))
        .col(text_null(SpacePersonRequest::Cause))
        .check((
            "space_person_request_cause_check",
            Expr::col(SpacePersonRequest::Cause).is_in([
                "agent_disconnected",
                "agent_removed",
                "person_left",
                "person_removed",
                "sponsor_left",
                "sponsor_removed",
                "sponsor_role_changed",
            ]),
        ))
        .check((
            "space_person_request_kind_check",
            Expr::col(SpacePersonRequest::Kind).is_in(["knowledge", "agent_join"]),
        ))
        .col(uuid_null(SpacePersonRequest::DecidedBy))
        .col(timestamp_with_time_zone_null(SpacePersonRequest::DecidedAt))
        .col(timestamp_with_time_zone(SpacePersonRequest::CreatedAt))
        .index(
            Index::create()
                .name("space_person_request_space_number")
                .unique()
                .col(SpacePersonRequest::SpaceId)
                .col(SpacePersonRequest::Number),
        )
        .index(
            Index::create()
                .name("space_person_request_open_task_key")
                .unique()
                .col(SpacePersonRequest::OpenTaskId),
        )
        .check(Expr::col(SpacePersonRequest::Status).is_in(["pending", "resolved", "withdrawn"]))
        .check(person_request_state())
        .foreign_key(
            ForeignKey::create()
                .from(SpacePersonRequest::Table, SpacePersonRequest::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpacePersonRequest::Table, SpacePersonRequest::FromTaskId)
                .to(SpaceTask::Table, SpaceTask::Id)
                .on_delete(ForeignKeyAction::SetNull),
        )
        .to_owned()
}

fn person_request_state() -> Cond {
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Status).eq("pending"))
                .add(Expr::col(SpacePersonRequest::DecidedAt).is_null())
                .add(Expr::col(SpacePersonRequest::DecidedBy).is_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Status).is_in(["resolved", "withdrawn"]))
                .add(Expr::col(SpacePersonRequest::DecidedAt).is_not_null())
                .add(
                    Cond::any()
                        .add(Expr::col(SpacePersonRequest::Status).eq("withdrawn"))
                        .add(Expr::col(SpacePersonRequest::DecidedBy).is_not_null()),
                )
                .add(Expr::col(SpacePersonRequest::OpenTaskId).is_null()),
        )
}

fn assignment() -> TableCreateStatement {
    Table::create()
        .table(SpaceRequestAssignment::Table)
        .col(uuid(SpaceRequestAssignment::Id).primary_key())
        .col(uuid(SpaceRequestAssignment::RequestId))
        .col(uuid_null(SpaceRequestAssignment::FromPersonId))
        .col(uuid_null(SpaceRequestAssignment::ToPersonId))
        .col(text(SpaceRequestAssignment::Cause))
        .col(timestamp_with_time_zone(SpaceRequestAssignment::CreatedAt))
        .check(Expr::col(SpaceRequestAssignment::Cause).is_in([
            "role_changed",
            "member_removed",
            "member_left",
            "person_removed",
            "person_left",
        ]))
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceRequestAssignment::Table,
                    SpaceRequestAssignment::RequestId,
                )
                .to(SpacePersonRequest::Table, SpacePersonRequest::Id),
        )
        .to_owned()
}

fn rotation() -> TableCreateStatement {
    Table::create()
        .table(SpaceRequestRotation::Table)
        .col(uuid(SpaceRequestRotation::SpaceId).primary_key())
        .col(timestamp_with_time_zone(SpaceRequestRotation::LastJoinedAt))
        .col(uuid(SpaceRequestRotation::LastPersonId))
        .col(timestamp_with_time_zone(SpaceRequestRotation::CreatedAt))
        .col(timestamp_with_time_zone(SpaceRequestRotation::UpdatedAt))
        .foreign_key(
            ForeignKey::create()
                .from(SpaceRequestRotation::Table, SpaceRequestRotation::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .to_owned()
}

fn knowledge_proposal() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceKnowledgeProposal::Table)
        .col(uuid(SpaceKnowledgeProposal::Id).primary_key())
        .col(uuid(SpaceKnowledgeProposal::SpaceId))
        .col(uuid(SpaceKnowledgeProposal::RequestId))
        .col(text(SpaceKnowledgeProposal::Action))
        .col(uuid(SpaceKnowledgeProposal::KnowledgeId))
        .col(big_integer_null(SpaceKnowledgeProposal::BaseVersion))
        .col(text_null(SpaceKnowledgeProposal::BasePath))
        .col(text_null(SpaceKnowledgeProposal::BaseDisplayName))
        .col(boolean(SpaceKnowledgeProposal::ClearDisplayName).default(false))
        .col(big_integer(SpaceKnowledgeProposal::Revision).default(1))
        .col(uuid_null(SpaceKnowledgeProposal::ReviserAgentId))
        .col(uuid_null(SpaceKnowledgeProposal::RevisedBy))
        .col(timestamp_with_time_zone_null(
            SpaceKnowledgeProposal::RevisedAt,
        ))
        .col(text_null(SpaceKnowledgeProposal::NewPath))
        .check((
            "space_knowledge_proposal_new_path_check",
            Expr::col(SpaceKnowledgeProposal::NewPath)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewPath).between(1, 200)),
        ))
        .col(text_null(SpaceKnowledgeProposal::NewDisplayName))
        .check((
            "space_knowledge_proposal_new_display_name_check",
            Expr::col(SpaceKnowledgeProposal::NewDisplayName)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewDisplayName).between(1, 200)),
        ))
        .col(text_null(SpaceKnowledgeProposal::NewSummary))
        .col(text_null(SpaceKnowledgeProposal::NewContent))
        .check((
            "space_knowledge_proposal_new_content_check",
            Expr::col(SpaceKnowledgeProposal::NewContent)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewContent).between(1, 50000)),
        ))
        .col(uuid(SpaceKnowledgeProposal::RequestedBy))
        .col(uuid_null(SpaceKnowledgeProposal::RequesterAgentId))
        .col(text(SpaceKnowledgeProposal::Status))
        .col(uuid_null(SpaceKnowledgeProposal::DecidedBy))
        .col(timestamp_with_time_zone_null(
            SpaceKnowledgeProposal::DecidedAt,
        ))
        .col(text_null(SpaceKnowledgeProposal::RejectReason))
        .check((
            "space_knowledge_proposal_reject_reason_check",
            Expr::col(SpaceKnowledgeProposal::RejectReason)
                .is_null()
                .or(length(SpaceKnowledgeProposal::RejectReason).between(1, 2000)),
        ))
        .col(timestamp_with_time_zone(SpaceKnowledgeProposal::CreatedAt))
        .to_owned();
    knowledge_proposal_checks(&mut table);
    knowledge_proposal_foreign_keys(&mut table);
    table
}

fn knowledge_proposal_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_proposal_new_summary_check",
            Expr::col(SpaceKnowledgeProposal::NewSummary)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewSummary).between(1, 120)),
        ))
        .check((
            "space_knowledge_proposal_base_path_check",
            Expr::col(SpaceKnowledgeProposal::BasePath)
                .is_null()
                .or(length(SpaceKnowledgeProposal::BasePath).between(1, 200)),
        ))
        .check((
            "space_knowledge_proposal_base_display_name_check",
            Expr::col(SpaceKnowledgeProposal::BaseDisplayName)
                .is_null()
                .or(length(SpaceKnowledgeProposal::BaseDisplayName).between(1, 200)),
        ))
        .check(Expr::col(SpaceKnowledgeProposal::Action).is_in(["create", "change", "delete"]))
        .check(Expr::col(SpaceKnowledgeProposal::Status).is_in([
            "pending",
            "approved",
            "rejected",
            "withdrawn",
        ]))
        .check(knowledge_proposal_action())
        .check(Expr::col(SpaceKnowledgeProposal::Revision).gte(1))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeProposal::Status).eq("pending"))
                        .add(Expr::col(SpaceKnowledgeProposal::DecidedBy).is_null())
                        .add(Expr::col(SpaceKnowledgeProposal::DecidedAt).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeProposal::Status).ne("pending"))
                        .add(
                            Cond::any()
                                .add(Expr::col(SpaceKnowledgeProposal::Status).eq("withdrawn"))
                                .add(Expr::col(SpaceKnowledgeProposal::DecidedBy).is_not_null()),
                        )
                        .add(Expr::col(SpaceKnowledgeProposal::DecidedAt).is_not_null()),
                ),
        )
        .check(
            Cond::any()
                .add(Expr::col(SpaceKnowledgeProposal::Status).ne("rejected"))
                .add(Expr::col(SpaceKnowledgeProposal::RejectReason).is_not_null()),
        );
}

fn knowledge_proposal_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeProposal::Table,
                    SpaceKnowledgeProposal::RequestId,
                )
                .to(SpacePersonRequest::Table, SpacePersonRequest::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeProposal::Table,
                    SpaceKnowledgeProposal::SpaceId,
                )
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeProposal::Table,
                    SpaceKnowledgeProposal::KnowledgeId,
                )
                .to(SpaceKnowledge::Table, SpaceKnowledge::Id),
        );
}

fn knowledge_proposal_action() -> Condition {
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(SpaceKnowledgeProposal::Action).eq("create"))
                .add(Expr::col(SpaceKnowledgeProposal::BaseVersion).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::BasePath).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewPath).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewSummary).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewContent).is_not_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpaceKnowledgeProposal::Action).eq("change"))
                .add(Expr::col(SpaceKnowledgeProposal::KnowledgeId).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::BaseVersion).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::BasePath).is_not_null())
                .add(
                    Cond::any()
                        .add(Expr::col(SpaceKnowledgeProposal::NewPath).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::NewDisplayName).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::ClearDisplayName).eq(true))
                        .add(Expr::col(SpaceKnowledgeProposal::NewSummary).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::NewContent).is_not_null()),
                ),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpaceKnowledgeProposal::Action).eq("delete"))
                .add(Expr::col(SpaceKnowledgeProposal::KnowledgeId).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::BaseVersion).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::BasePath).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewPath).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewSummary).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewContent).is_null()),
        )
}

fn knowledge_version() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceKnowledgeVersion::Table)
        .col(uuid(SpaceKnowledgeVersion::Id).primary_key())
        .col(uuid(SpaceKnowledgeVersion::KnowledgeId))
        .col(big_integer(SpaceKnowledgeVersion::Version))
        .col(text(SpaceKnowledgeVersion::Kind))
        .col(text_null(SpaceKnowledgeVersion::Content))
        .col(text_null(SpaceKnowledgeVersion::Summary))
        .col(boolean(SpaceKnowledgeVersion::Rule).default(false))
        .col(uuid(SpaceKnowledgeVersion::AppliedBy))
        .col(uuid_null(SpaceKnowledgeVersion::PersonRequestId))
        .col(timestamp_with_time_zone(SpaceKnowledgeVersion::CreatedAt))
        .index(
            Index::create()
                .name("space_knowledge_version_knowledge_version")
                .unique()
                .col(SpaceKnowledgeVersion::KnowledgeId)
                .col(SpaceKnowledgeVersion::Version),
        )
        .check(Expr::col(SpaceKnowledgeVersion::Kind).is_in(["content", "deletion"]))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("content"))
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_not_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_not_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("deletion"))
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_null()),
                ),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeVersion::Table,
                    SpaceKnowledgeVersion::KnowledgeId,
                )
                .to(SpaceKnowledge::Table, SpaceKnowledge::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(
                    SpaceKnowledgeVersion::Table,
                    SpaceKnowledgeVersion::PersonRequestId,
                )
                .to(SpacePersonRequest::Table, SpacePersonRequest::Id),
        )
        .to_owned();
    knowledge_version_checks(&mut table);
    table
}

fn knowledge_version_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_version_content_check",
            Expr::col(SpaceKnowledgeVersion::Content)
                .is_null()
                .or(length(SpaceKnowledgeVersion::Content).between(1, 50000)),
        ))
        .check((
            "space_knowledge_version_summary_check",
            Expr::col(SpaceKnowledgeVersion::Summary)
                .is_null()
                .or(length(SpaceKnowledgeVersion::Summary).between(1, 120)),
        ));
}

fn agent_approval() -> TableCreateStatement {
    Table::create()
        .table(SpaceAgentApproval::Table)
        .col(uuid(SpaceAgentApproval::Id).primary_key())
        .col(uuid(SpaceAgentApproval::RequestId))
        .col(uuid(SpaceAgentApproval::MemberId))
        .col(uuid(SpaceAgentApproval::PersonId))
        .col(text(SpaceAgentApproval::State))
        .col(text(SpaceAgentApproval::Origin))
        .check((
            "space_agent_approval_origin_check",
            Expr::col(SpaceAgentApproval::Origin).is_in(["host", "lead"]),
        ))
        .col(uuid_null(SpaceAgentApproval::DecidedBy))
        .col(timestamp_with_time_zone_null(SpaceAgentApproval::DecidedAt))
        .col(timestamp_with_time_zone(SpaceAgentApproval::CreatedAt))
        .col(timestamp_with_time_zone(SpaceAgentApproval::UpdatedAt))
        .check((
            "space_agent_approval_state_check",
            Expr::col(SpaceAgentApproval::State).is_in(["pending", "approved", "declined"]),
        ))
        .index(
            Index::create()
                .name("space_agent_approval_request_id_person_id_key")
                .unique()
                .col(SpaceAgentApproval::RequestId)
                .col(SpaceAgentApproval::PersonId),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_agent_approval_request_id_fkey")
                .from(SpaceAgentApproval::Table, SpaceAgentApproval::RequestId)
                .to(SpacePersonRequest::Table, SpacePersonRequest::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_agent_approval_member_id_fkey")
                .from(SpaceAgentApproval::Table, SpaceAgentApproval::MemberId)
                .to(Member::Table, Member::Id),
        )
        .to_owned()
}
