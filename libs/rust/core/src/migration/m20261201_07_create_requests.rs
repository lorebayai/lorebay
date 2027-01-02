use lorebay_types::{INDEXED_LINE_CEILING, LINE_CEILING, TEXT_CEILING};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, boolean_null, integer, json_binary_null, text,
    text_null, text_uniq, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::*;
use super::{composite_fk, index, length};

const RELAY_OPERATIONS: [&str; 17] = [
    "answer_request",
    "approve_request",
    "decline_request",
    "decline_knowledge",
    "approve_knowledge",
    "up_to_date_knowledge",
    "accept_task",
    "return_task",
    "decline_task",
    "approve_goal",
    "decline_goal",
    "confirm_goal",
    "ack_goal",
    "answer_goal",
    "accept_goal",
    "offer_goal",
    "not_yet_goal",
];

const ARRIVAL_KINDS: [&str; 26] = [
    "handoff",
    "answer",
    "cancellation",
    "request",
    "acceptance",
    "return",
    "decline",
    "goal_returned",
    "goal_changed",
    "goal_reopened",
    "goal_dropped",
    "goal_achieved",
    "goal_acknowledged",
    "goal_answered",
    "goal_not_yet",
    "goal_ready",
    "pursuit_released",
    "upstream_canceled",
    "blocker_removed",
    "check_flipped",
    "plan_result",
    "not_in_plan",
    "withdrawal",
    "not_me",
    "suggestion",
    "link_reported",
];

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(person_request()).await?;
        create_request_children(manager).await?;
        create_attachment_spans(manager).await?;
        create_hold_indexes(manager).await?;
        manager.create_table(knowledge_proposal()).await?;
        manager.create_table(knowledge_proposal_revision()).await?;
        manager
            .create_index(index(
                "space_knowledge_proposal_revision_tenant_id_author_idx",
                SpaceKnowledgeProposalRevision::Table,
                [
                    SpaceKnowledgeProposalRevision::TenantId,
                    SpaceKnowledgeProposalRevision::AuthorPersonId,
                ],
            ))
            .await?;
        create_knowledge_proposal_views(manager).await?;
        create_knowledge_approval_outcomes(manager).await?;
        create_request_relay(manager).await?;
        manager.create_table(agent_approval()).await?;
        manager.create_table(assignment()).await?;
        manager.create_table(rotation()).await?;
        create_knowledge_versions(manager).await?;
        manager.create_table(arrival_counter()).await?;
        manager.create_table(arrival()).await?;
        manager.create_table(arrival_ack()).await?;
        create_step_up(manager).await?;
        create_request_opener(manager).await?;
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
        manager
            .create_index(index(
                "space_person_request_tenant_status",
                SpacePersonRequest::Table,
                [
                    SpacePersonRequest::TenantId,
                    SpacePersonRequest::Status,
                    SpacePersonRequest::CreatedAt,
                ],
            ))
            .await?;
        request_indexes(manager).await?;
        Ok(())
    }
}

fn person_request() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(SpacePersonRequest::Table)
        .col(uuid(SpacePersonRequest::Id).primary_key())
        .col(uuid(SpacePersonRequest::TenantId))
        .col(uuid_null(SpacePersonRequest::SpaceId))
        .col(big_integer_null(SpacePersonRequest::Number))
        .col(text_uniq(SpacePersonRequest::LinkToken))
        .col(uuid(SpacePersonRequest::RequestedBy))
        .col(uuid_null(SpacePersonRequest::RequesterAgentId))
        .col(text_null(SpacePersonRequest::Operation))
        .col(json_binary_null(SpacePersonRequest::Arguments))
        .col(boolean(SpacePersonRequest::OpenedForJoin).default(false))
        .col(uuid_null(SpacePersonRequest::ReversesDecision))
        .check(("space_person_request_reverses_check", reversal()))
        .col(uuid_null(SpacePersonRequest::FromTaskId))
        .col(boolean(SpacePersonRequest::FromTaskDeleted).default(false))
        .col(uuid_null(SpacePersonRequest::OpenTaskId))
        .col(uuid_null(SpacePersonRequest::GoalId))
        .col(json_binary_null(SpacePersonRequest::Gate))
        .col(uuid_null(SpacePersonRequest::WaitsOn))
        .col(text(SpacePersonRequest::Status))
        .col(text(SpacePersonRequest::Kind))
        .col(text_null(SpacePersonRequest::Cause))
        .col(text_null(SpacePersonRequest::Reason))
        .col(text_null(SpacePersonRequest::ReasonCode))
        .col(json_binary_null(SpacePersonRequest::ReasonValues))
        .col(uuid_null(SpacePersonRequest::DecidedBy))
        .col(timestamp_with_time_zone_null(SpacePersonRequest::DecidedAt))
        .col(timestamp_with_time_zone(SpacePersonRequest::CreatedAt))
        .index(
            Index::create()
                .name("space_person_request_tenant_id_id_key")
                .unique()
                .col(SpacePersonRequest::TenantId)
                .col(SpacePersonRequest::Id),
        )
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
        );
    table.check(("space_person_request_gate_check", gate_approval()));
    person_request_checks_and_keys(&mut table);
    request_checks(&mut table);
    request_reason_checks(&mut table);
    request_columns(&mut table);
    table
}

fn gate_approval() -> Cond {
    Cond::any()
        .add(Expr::col(SpacePersonRequest::Gate).is_null())
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Kind).eq("approval"))
                .add(Expr::col(SpacePersonRequest::GoalId).is_not_null()),
        )
}

fn reversal() -> Cond {
    Cond::any()
        .add(Expr::col(SpacePersonRequest::ReversesDecision).is_null())
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Kind).is_in(["knowledge", "goal_change"]))
                .add(Expr::col(SpacePersonRequest::RequesterAgentId).is_null())
                .add(Expr::col(SpacePersonRequest::FromTaskId).is_null()),
        )
}

// A control operation's Approval, which only an agent's own ask opens.
fn control_operation() -> Cond {
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::Operation).is_null())
                .add(Expr::col(SpacePersonRequest::Arguments).is_null()),
        )
        .add(
            Cond::all()
                .add(length(SpacePersonRequest::Operation).between(1, 64))
                .add(Expr::col(SpacePersonRequest::Arguments).is_not_null())
                .add(Expr::col(SpacePersonRequest::Kind).eq("approval"))
                .add(Expr::col(SpacePersonRequest::HostKind).is_null())
                .add(Expr::col(SpacePersonRequest::FromTaskId).is_null())
                .add(Expr::col(SpacePersonRequest::RequesterAgentId).is_not_null()),
        )
}

fn person_request_checks_and_keys(table: &mut TableCreateStatement) {
    table
        .check((
            "space_person_request_status_check",
            Expr::col(SpacePersonRequest::Status).is_in([
                "pending",
                "resolved",
                "withdrawn",
                "stale",
            ]),
        ))
        .check(("space_person_request_state_check", person_request_state()))
        .check(("space_person_request_operation_check", control_operation()))
        .check((
            "space_person_request_link_token_check",
            length(SpacePersonRequest::LinkToken).eq(8),
        ))
        .check((
            "space_person_request_space_number_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::SpaceId).is_null())
                        .add(Expr::col(SpacePersonRequest::Number).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::SpaceId).is_not_null())
                        .add(Expr::col(SpacePersonRequest::Number).is_not_null()),
                ),
        ));
    person_request_foreign_keys(table);
}

fn person_request_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_space_id_fkey",
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_requested_by_fkey",
            SpacePersonRequest::Table,
            (
                SpacePersonRequest::TenantId,
                SpacePersonRequest::RequestedBy,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_from_task_id_fkey",
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::FromTaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_open_task_id_fkey",
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::OpenTaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_space_id_goal_id_fkey",
            SpacePersonRequest::Table,
            (
                SpacePersonRequest::TenantId,
                SpacePersonRequest::SpaceId,
                SpacePersonRequest::GoalId,
            ),
            SpaceGoal::Table,
            (SpaceGoal::TenantId, SpaceGoal::SpaceId, SpaceGoal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_waits_on_fkey",
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::WaitsOn),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_decided_by_fkey",
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::DecidedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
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
                .add(Expr::col(SpacePersonRequest::Status).is_in([
                    "resolved",
                    "withdrawn",
                    "stale",
                ]))
                .add(Expr::col(SpacePersonRequest::DecidedAt).is_not_null())
                .add(
                    Cond::any()
                        .add(Expr::col(SpacePersonRequest::Status).is_in(["withdrawn", "stale"]))
                        .add(Expr::col(SpacePersonRequest::DecidedBy).is_not_null())
                        .add(server_approval()),
                )
                .add(Expr::col(SpacePersonRequest::OpenTaskId).is_null()),
        )
}

// Only a server's own approval of a join it held resolves a request with no decider.
fn server_approval() -> Cond {
    Cond::all()
        .add(Expr::col(SpacePersonRequest::OpenedForJoin).eq(true))
        // A check passes on null, so a row with no decision must fail here.
        .add(Expr::col(SpacePersonRequest::ResolutionDecision).is_not_null())
        .add(Expr::col(SpacePersonRequest::ResolutionDecision).eq("approve_request"))
}

fn assignment() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceRequestAssignment::Table)
        .col(uuid(SpaceRequestAssignment::Id).primary_key())
        .col(uuid(SpaceRequestAssignment::TenantId))
        .col(uuid(SpaceRequestAssignment::RequestId))
        .col(uuid_null(SpaceRequestAssignment::FromPersonId))
        .col(uuid_null(SpaceRequestAssignment::ToPersonId))
        .col(uuid_null(SpaceRequestAssignment::ByPersonId))
        .col(text(SpaceRequestAssignment::Cause))
        .col(text_null(SpaceRequestAssignment::Reason))
        .col(timestamp_with_time_zone(SpaceRequestAssignment::CreatedAt))
        .check(Expr::col(SpaceRequestAssignment::Cause).is_in([
            "role_changed",
            "goal_accepted",
            "member_removed",
            "member_left",
            "person_removed",
            "person_left",
            "handed_off",
            "reassigned",
        ]))
        .check((
            "space_request_assignment_reason_check",
            Expr::col(SpaceRequestAssignment::Reason)
                .is_null()
                .or(length(SpaceRequestAssignment::Reason).between(1, TEXT_CEILING)),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_assignment_tenant_id_request_id_fkey",
            SpaceRequestAssignment::Table,
            (
                SpaceRequestAssignment::TenantId,
                SpaceRequestAssignment::RequestId,
            ),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .to_owned();
    assignment_people(&mut table);
    table
}

fn assignment_people(table: &mut TableCreateStatement) {
    for (name, col) in [
        (
            "space_request_assignment_tenant_id_from_person_id_fkey",
            SpaceRequestAssignment::FromPersonId,
        ),
        (
            "space_request_assignment_tenant_id_to_person_id_fkey",
            SpaceRequestAssignment::ToPersonId,
        ),
        (
            "space_request_assignment_tenant_id_by_person_id_fkey",
            SpaceRequestAssignment::ByPersonId,
        ),
    ] {
        table.foreign_key(&mut composite_fk(
            name,
            SpaceRequestAssignment::Table,
            (SpaceRequestAssignment::TenantId, col),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
    }
}

fn rotation() -> TableCreateStatement {
    Table::create()
        .table(SpaceRequestRotation::Table)
        .col(uuid(SpaceRequestRotation::SpaceId).primary_key())
        .col(uuid(SpaceRequestRotation::TenantId))
        .col(timestamp_with_time_zone(SpaceRequestRotation::LastJoinedAt))
        .col(uuid(SpaceRequestRotation::LastPersonId))
        .col(timestamp_with_time_zone(SpaceRequestRotation::CreatedAt))
        .col(timestamp_with_time_zone(SpaceRequestRotation::UpdatedAt))
        .foreign_key(&mut composite_fk(
            "space_request_rotation_tenant_id_space_id_fkey",
            SpaceRequestRotation::Table,
            (
                SpaceRequestRotation::TenantId,
                SpaceRequestRotation::SpaceId,
            ),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_rotation_tenant_id_last_person_id_fkey",
            SpaceRequestRotation::Table,
            (
                SpaceRequestRotation::TenantId,
                SpaceRequestRotation::LastPersonId,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

fn knowledge_proposal() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceKnowledgeProposal::Table)
        .col(uuid(SpaceKnowledgeProposal::Id).primary_key())
        .col(uuid(SpaceKnowledgeProposal::TenantId))
        .col(uuid(SpaceKnowledgeProposal::SpaceId))
        .col(uuid(SpaceKnowledgeProposal::RequestId))
        .col(text(SpaceKnowledgeProposal::Action))
        .col(uuid(SpaceKnowledgeProposal::KnowledgeId))
        .col(json_binary_null(SpaceKnowledgeProposal::AttachedFileIds))
        .col(json_binary_null(SpaceKnowledgeProposal::RemovedFileIds))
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
        .col(text_null(SpaceKnowledgeProposal::Rationale))
        .col(text_null(SpaceKnowledgeProposal::NewDisplayName))
        .col(text_null(SpaceKnowledgeProposal::NewSummary))
        .check((
            "space_knowledge_proposal_new_summary_check",
            Expr::col(SpaceKnowledgeProposal::NewSummary)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewSummary).between(1, LINE_CEILING)),
        ))
        .col(text(SpaceKnowledgeProposal::TextFolded).default(""))
        .col(text_null(SpaceKnowledgeProposal::NewContent))
        .check((
            "space_knowledge_proposal_new_content_check",
            Expr::col(SpaceKnowledgeProposal::NewContent)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewContent).between(1, TEXT_CEILING)),
        ))
        .col(boolean_null(SpaceKnowledgeProposal::NewRule))
        .col(uuid(SpaceKnowledgeProposal::RequestedBy))
        .col(uuid_null(SpaceKnowledgeProposal::RequesterAgentId))
        .col(text(SpaceKnowledgeProposal::Status))
        .col(uuid_null(SpaceKnowledgeProposal::DecisionId))
        .col(uuid_null(SpaceKnowledgeProposal::DecidedBy))
        .col(timestamp_with_time_zone_null(
            SpaceKnowledgeProposal::DecidedAt,
        ))
        .col(boolean(SpaceKnowledgeProposal::Edited).default(false))
        .col(json_binary_null(SpaceKnowledgeProposal::HeldEdit))
        .col(uuid_null(SpaceKnowledgeProposal::HeldEditBy))
        .col(text_null(SpaceKnowledgeProposal::DeclineReason))
        .col(uuid_null(SpaceKnowledgeProposal::DeclineDuplicateOf))
        .col(text_null(SpaceKnowledgeProposal::RejectReason))
        .col(timestamp_with_time_zone(SpaceKnowledgeProposal::CreatedAt))
        .to_owned();
    knowledge_proposal_decision_columns(&mut table);
    knowledge_proposal_decline_checks(&mut table);
    knowledge_proposal_checks(&mut table);
    knowledge_proposal_foreign_keys(&mut table);
    table
}

fn knowledge_proposal_checks(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("space_knowledge_proposal_tenant_id_id_key")
                .unique()
                .col(SpaceKnowledgeProposal::TenantId)
                .col(SpaceKnowledgeProposal::Id),
        )
        .index(
            Index::create()
                .name("space_knowledge_proposal_entry_id_key")
                .unique()
                .col(SpaceKnowledgeProposal::TenantId)
                .col(SpaceKnowledgeProposal::SpaceId)
                .col(SpaceKnowledgeProposal::KnowledgeId)
                .col(SpaceKnowledgeProposal::Id),
        );
    knowledge_proposal_text_checks(table);
    table
        .check(Expr::col(SpaceKnowledgeProposal::Action).is_in(["create", "change", "delete"]))
        .check((
            "space_knowledge_proposal_status_check",
            Expr::col(SpaceKnowledgeProposal::Status).is_in([
                "pending",
                "approved",
                "dismissed",
                "rejected",
                "withdrawn",
                "stale",
            ]),
        ))
        .check(knowledge_proposal_action())
        .check(Expr::col(SpaceKnowledgeProposal::Revision).gte(1))
        .check((
            "space_knowledge_proposal_state_check",
            knowledge_proposal_state(),
        ));
    knowledge_proposal_held_edit_checks(table);
    knowledge_proposal_erasure_checks(table);
}

fn knowledge_proposal_erasure_checks(table: &mut TableCreateStatement) {
    use SpaceKnowledgeProposal as P;
    table
        .col(uuid_null(P::ErasedBy))
        .col(timestamp_with_time_zone_null(P::ErasedAt));
    table.check((
        "space_knowledge_proposal_erasure_check",
        Cond::any()
            .add(
                Cond::all()
                    .add(Expr::col(P::ErasedBy).is_null())
                    .add(Expr::col(P::ErasedAt).is_null()),
            )
            .add(
                Cond::all()
                    .add(Expr::col(P::ErasedBy).is_not_null())
                    .add(Expr::col(P::ErasedAt).is_not_null())
                    .add(Expr::col(P::Rationale).is_null())
                    .add(Expr::col(P::NewPath).is_null())
                    .add(Expr::col(P::NewDisplayName).is_null())
                    .add(Expr::col(P::NewSummary).is_null())
                    .add(Expr::col(P::NewContent).is_null())
                    .add(Expr::col(P::NewRule).is_null())
                    .add(Expr::col(P::ClearDisplayName).eq(false)),
            ),
    ));
}

fn knowledge_proposal_text_checks(table: &mut TableCreateStatement) {
    table
        .check(
            (
                "space_knowledge_proposal_new_display_name_check",
                Expr::col(SpaceKnowledgeProposal::NewDisplayName)
                    .is_null()
                    .or(length(SpaceKnowledgeProposal::NewDisplayName)
                        .between(1, INDEXED_LINE_CEILING)),
            ),
        )
        .check((
            "space_knowledge_proposal_new_path_check",
            Expr::col(SpaceKnowledgeProposal::NewPath)
                .is_null()
                .or(length(SpaceKnowledgeProposal::NewPath).between(1, INDEXED_LINE_CEILING)),
        ))
        .check((
            "space_knowledge_proposal_rationale_check",
            Expr::col(SpaceKnowledgeProposal::Rationale)
                .is_null()
                .or(length(SpaceKnowledgeProposal::Rationale).between(1, LINE_CEILING)),
        ))
        .check((
            "space_knowledge_proposal_base_path_check",
            Expr::col(SpaceKnowledgeProposal::BasePath)
                .is_null()
                .or(length(SpaceKnowledgeProposal::BasePath).between(1, INDEXED_LINE_CEILING)),
        ))
        .check((
            "space_knowledge_proposal_base_display_name_check",
            Expr::col(SpaceKnowledgeProposal::BaseDisplayName)
                .is_null()
                .or(length(SpaceKnowledgeProposal::BaseDisplayName)
                    .between(1, INDEXED_LINE_CEILING)),
        ));
}

fn knowledge_proposal_held_edit_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_proposal_held_edit_pair_check",
            Expr::col(SpaceKnowledgeProposal::HeldEdit)
                .is_null()
                .eq(Expr::col(SpaceKnowledgeProposal::HeldEditBy).is_null()),
        ))
        .check((
            "space_knowledge_proposal_held_edit_pending_check",
            Expr::col(SpaceKnowledgeProposal::HeldEditBy)
                .is_null()
                .or(Expr::col(SpaceKnowledgeProposal::Status).eq("pending")),
        ));
}

fn knowledge_proposal_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_space_id_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::SpaceId,
            ),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_request_id_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::RequestId,
            ),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_knowledge_id_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::KnowledgeId,
            ),
            SpaceKnowledge::Table,
            (SpaceKnowledge::TenantId, SpaceKnowledge::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_decline_duplicate_of_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::DeclineDuplicateOf,
            ),
            SpaceKnowledge::Table,
            (SpaceKnowledge::TenantId, SpaceKnowledge::Id),
        ));
    knowledge_proposal_person_foreign_keys(table);
}

fn knowledge_proposal_person_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_requested_by_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::RequestedBy,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_revised_by_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::RevisedBy,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_decided_by_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::DecidedBy,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_tenant_id_held_edit_by_fkey",
            SpaceKnowledgeProposal::Table,
            (
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::HeldEditBy,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn knowledge_proposal_action() -> Condition {
    Cond::any()
        .add(Expr::col(SpaceKnowledgeProposal::ErasedAt).is_not_null())
        .add(
            Cond::all()
                .add(Expr::col(SpaceKnowledgeProposal::Action).eq("create"))
                .add(Expr::col(SpaceKnowledgeProposal::BaseVersion).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::BasePath).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewPath).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewSummary).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewContent).is_not_null())
                .add(Expr::col(SpaceKnowledgeProposal::RemovedFileIds).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewRule).is_null()),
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
                        .add(Expr::col(SpaceKnowledgeProposal::NewContent).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::AttachedFileIds).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::RemovedFileIds).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::NewRule).is_not_null()),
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
                .add(Expr::col(SpaceKnowledgeProposal::NewContent).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::AttachedFileIds).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::RemovedFileIds).is_null())
                .add(Expr::col(SpaceKnowledgeProposal::NewRule).is_null()),
        )
}

fn knowledge_proposal_revision() -> TableCreateStatement {
    use SpaceKnowledgeProposalRevision as R;
    let mut table = Table::create()
        .table(R::Table)
        .col(uuid(R::ProposalId))
        .col(big_integer(R::Revision))
        .col(uuid(R::TenantId))
        .col(big_integer_null(R::BaseVersion))
        .col(text_null(R::BasePath))
        .col(text_null(R::BaseDisplayName))
        .col(boolean(R::Remove))
        .col(text_null(R::Rationale))
        .col(boolean(R::ClearDisplayName))
        .col(text_null(R::NewPath))
        .col(text_null(R::NewDisplayName))
        .col(text_null(R::NewSummary))
        .col(text_null(R::NewContent))
        .col(boolean_null(R::NewRule))
        .col(uuid(R::AuthorPersonId))
        .col(uuid_null(R::AuthorAgentId))
        .col(timestamp_with_time_zone(R::WrittenAt))
        .primary_key(
            Index::create()
                .name("space_knowledge_proposal_revision_pkey")
                .col(R::ProposalId)
                .col(R::Revision),
        )
        .check((
            "space_knowledge_proposal_revision_revision_check",
            Expr::col(R::Revision).gte(1),
        ))
        .to_owned();
    knowledge_proposal_revision_checks(&mut table);
    table
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_revision_tenant_id_proposal_id_fkey",
            R::Table,
            (R::TenantId, R::ProposalId),
            SpaceKnowledgeProposal::Table,
            (SpaceKnowledgeProposal::TenantId, SpaceKnowledgeProposal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_revision_tenant_id_author_fkey",
            R::Table,
            (R::TenantId, R::AuthorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
    table
}

fn knowledge_proposal_revision_checks(table: &mut TableCreateStatement) {
    use SpaceKnowledgeProposalRevision as R;
    for (name, column, max) in [
        ("base_path", R::BasePath, INDEXED_LINE_CEILING),
        (
            "base_display_name",
            R::BaseDisplayName,
            INDEXED_LINE_CEILING,
        ),
        ("rationale", R::Rationale, LINE_CEILING),
        ("new_path", R::NewPath, INDEXED_LINE_CEILING),
        ("new_display_name", R::NewDisplayName, INDEXED_LINE_CEILING),
        ("new_summary", R::NewSummary, LINE_CEILING),
        ("new_content", R::NewContent, TEXT_CEILING),
    ] {
        table.check((
            Alias::new(format!("space_knowledge_proposal_revision_{name}_check")),
            Expr::col(column)
                .is_null()
                .or(length(column).between(1, max)),
        ));
    }
}

async fn create_knowledge_proposal_views(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(knowledge_proposal_view()).await?;
    manager
        .create_index(index(
            "space_knowledge_proposal_view_tenant_id_person_id_idx",
            SpaceKnowledgeProposalView::Table,
            [
                SpaceKnowledgeProposalView::TenantId,
                SpaceKnowledgeProposalView::PersonId,
            ],
        ))
        .await?;
    manager
        .create_index(
            Index::create()
                .name("space_knowledge_proposal_view_tenant_proposal_person_key")
                .table(SpaceKnowledgeProposalView::Table)
                .col(SpaceKnowledgeProposalView::TenantId)
                .col(SpaceKnowledgeProposalView::ProposalId)
                .col(SpaceKnowledgeProposalView::PersonId)
                .unique()
                .to_owned(),
        )
        .await
}

fn knowledge_proposal_view() -> TableCreateStatement {
    use SpaceKnowledgeProposalView as V;
    Table::create()
        .table(V::Table)
        .col(uuid(V::Id).primary_key())
        .col(uuid(V::TenantId))
        .col(uuid(V::ProposalId))
        .col(uuid(V::PersonId))
        .col(text(V::ProposalHash))
        .col(timestamp_with_time_zone(V::CreatedAt))
        .col(timestamp_with_time_zone(V::UpdatedAt))
        .check((
            "space_knowledge_proposal_view_proposal_hash_check",
            length(V::ProposalHash).between(1, INDEXED_LINE_CEILING),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_view_tenant_id_proposal_id_fkey",
            V::Table,
            (V::TenantId, V::ProposalId),
            SpaceKnowledgeProposal::Table,
            (SpaceKnowledgeProposal::TenantId, SpaceKnowledgeProposal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_proposal_view_tenant_id_person_id_fkey",
            V::Table,
            (V::TenantId, V::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

async fn create_knowledge_approval_outcomes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(knowledge_approval_outcome()).await?;
    manager
        .create_index(index(
            "space_knowledge_approval_outcome_tenant_id_run_id_position_idx",
            SpaceKnowledgeApprovalOutcome::Table,
            [
                SpaceKnowledgeApprovalOutcome::TenantId,
                SpaceKnowledgeApprovalOutcome::RunId,
                SpaceKnowledgeApprovalOutcome::Position,
            ],
        ))
        .await?;
    manager
        .create_index(index(
            "space_knowledge_approval_outcome_tenant_proposal_idx",
            SpaceKnowledgeApprovalOutcome::Table,
            [
                SpaceKnowledgeApprovalOutcome::TenantId,
                SpaceKnowledgeApprovalOutcome::ProposalId,
            ],
        ))
        .await
}

fn knowledge_approval_outcome() -> TableCreateStatement {
    use SpaceKnowledgeApprovalOutcome as O;
    Table::create()
        .table(O::Table)
        .col(uuid(O::Id).primary_key())
        .col(uuid(O::TenantId))
        .col(uuid(O::SpaceId))
        .col(uuid(O::RunId))
        .col(integer(O::Position))
        .col(uuid(O::ProposalId))
        .col(text_null(O::RefusalCode))
        .col(text_null(O::RefusalMessage))
        .col(timestamp_with_time_zone(O::CreatedAt))
        .check((
            "space_knowledge_approval_outcome_position_check",
            Expr::col(O::Position).gte(0),
        ))
        .check((
            "space_knowledge_approval_outcome_refusal_code_check",
            Expr::col(O::RefusalCode)
                .is_null()
                .or(length(O::RefusalCode).between(1, INDEXED_LINE_CEILING)),
        ))
        .check((
            "space_knowledge_approval_outcome_refusal_message_check",
            Expr::col(O::RefusalMessage)
                .is_null()
                .or(length(O::RefusalMessage).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_knowledge_approval_outcome_refusal_pair_check",
            Expr::col(O::RefusalCode)
                .is_null()
                .eq(Expr::col(O::RefusalMessage).is_null()),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_approval_outcome_tenant_id_space_id_fkey",
            O::Table,
            (O::TenantId, O::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_approval_outcome_tenant_proposal_fkey",
            O::Table,
            (O::TenantId, O::ProposalId),
            SpaceKnowledgeProposal::Table,
            (SpaceKnowledgeProposal::TenantId, SpaceKnowledgeProposal::Id),
        ))
        .to_owned()
}

fn knowledge_version() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceKnowledgeVersion::Table)
        .col(uuid(SpaceKnowledgeVersion::Id).primary_key())
        .col(uuid(SpaceKnowledgeVersion::TenantId))
        .col(uuid(SpaceKnowledgeVersion::KnowledgeId))
        .col(big_integer(SpaceKnowledgeVersion::Version))
        .col(big_integer_null(SpaceKnowledgeVersion::TakesBack))
        .col(big_integer_null(SpaceKnowledgeVersion::RestoredFrom))
        .col(text(SpaceKnowledgeVersion::Kind))
        .col(text(SpaceKnowledgeVersion::Path))
        .col(text(SpaceKnowledgeVersion::PathKey))
        .col(text_null(SpaceKnowledgeVersion::DisplayName))
        .col(text_null(SpaceKnowledgeVersion::Content))
        .col(text_null(SpaceKnowledgeVersion::Summary))
        .col(json_binary_null(SpaceKnowledgeVersion::FileIds))
        .col(boolean(SpaceKnowledgeVersion::Rule).default(false))
        .col(uuid(SpaceKnowledgeVersion::AppliedBy))
        .col(uuid_null(SpaceKnowledgeVersion::PersonRequestId))
        .col(timestamp_with_time_zone(SpaceKnowledgeVersion::CreatedAt))
        .col(uuid_null(SpaceKnowledgeVersion::ErasedBy))
        .col(timestamp_with_time_zone_null(
            SpaceKnowledgeVersion::ErasedAt,
        ))
        .index(
            Index::create()
                .name("space_knowledge_version_knowledge_version")
                .unique()
                .col(SpaceKnowledgeVersion::KnowledgeId)
                .col(SpaceKnowledgeVersion::Version),
        )
        .to_owned();
    knowledge_version_foreign_keys(&mut table);
    knowledge_version_checks(&mut table);
    table
}

fn knowledge_version_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_knowledge_version_tenant_id_knowledge_id_fkey",
            SpaceKnowledgeVersion::Table,
            (
                SpaceKnowledgeVersion::TenantId,
                SpaceKnowledgeVersion::KnowledgeId,
            ),
            SpaceKnowledge::Table,
            (SpaceKnowledge::TenantId, SpaceKnowledge::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_version_tenant_id_applied_by_fkey",
            SpaceKnowledgeVersion::Table,
            (
                SpaceKnowledgeVersion::TenantId,
                SpaceKnowledgeVersion::AppliedBy,
            ),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_knowledge_version_tenant_id_person_request_id_fkey",
            SpaceKnowledgeVersion::Table,
            (
                SpaceKnowledgeVersion::TenantId,
                SpaceKnowledgeVersion::PersonRequestId,
            ),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ));
}

fn knowledge_version_checks(table: &mut TableCreateStatement) {
    table
        .check(Expr::col(SpaceKnowledgeVersion::Kind).is_in(["content", "deletion"]))
        .check(
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("content"))
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_not_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_not_null())
                        .add(Expr::col(SpaceKnowledgeVersion::ErasedAt).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("deletion"))
                        .add(Expr::col(SpaceKnowledgeVersion::ErasedAt).is_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::Kind).eq("content"))
                        .add(Expr::col(SpaceKnowledgeVersion::ErasedAt).is_not_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Content).is_null())
                        .add(Expr::col(SpaceKnowledgeVersion::Summary).is_null()),
                ),
        )
        .check(
            Expr::col(SpaceKnowledgeVersion::ErasedBy)
                .is_null()
                .eq(Expr::col(SpaceKnowledgeVersion::ErasedAt).is_null()),
        );
    knowledge_version_copy_checks(table);
}

fn knowledge_version_copy_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_version_takes_back_check",
            Cond::any()
                .add(Expr::col(SpaceKnowledgeVersion::TakesBack).is_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::TakesBack).gte(1))
                        .add(
                            Expr::col(SpaceKnowledgeVersion::TakesBack)
                                .lt(Expr::col(SpaceKnowledgeVersion::Version)),
                        ),
                ),
        ))
        .check((
            "space_knowledge_version_restored_from_check",
            Cond::any()
                .add(Expr::col(SpaceKnowledgeVersion::RestoredFrom).is_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeVersion::RestoredFrom).gte(1))
                        .add(
                            Expr::col(SpaceKnowledgeVersion::RestoredFrom)
                                .lt(Expr::col(SpaceKnowledgeVersion::Version)),
                        ),
                ),
        ))
        .check((
            "space_knowledge_version_path_check",
            length(SpaceKnowledgeVersion::Path).between(1, INDEXED_LINE_CEILING),
        ))
        .check((
            "space_knowledge_version_display_name_check",
            Expr::col(SpaceKnowledgeVersion::DisplayName)
                .is_null()
                .or(length(SpaceKnowledgeVersion::DisplayName).between(1, INDEXED_LINE_CEILING)),
        ))
        .check((
            "space_knowledge_version_content_check",
            Expr::col(SpaceKnowledgeVersion::Content)
                .is_null()
                .or(length(SpaceKnowledgeVersion::Content).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_knowledge_version_summary_check",
            Expr::col(SpaceKnowledgeVersion::Summary)
                .is_null()
                .or(length(SpaceKnowledgeVersion::Summary).between(1, LINE_CEILING)),
        ));
}

fn agent_approval() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceAgentApproval::Table)
        .col(uuid(SpaceAgentApproval::Id).primary_key())
        .col(uuid(SpaceAgentApproval::TenantId))
        .col(uuid(SpaceAgentApproval::RequestId))
        .col(uuid(SpaceAgentApproval::MemberId))
        .col(uuid(SpaceAgentApproval::PersonId))
        .col(text(SpaceAgentApproval::State))
        .col(text(SpaceAgentApproval::Origin))
        .col(text_null(SpaceAgentApproval::ReasonCode))
        .col(json_binary_null(SpaceAgentApproval::ReasonValues))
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
            Expr::col(SpaceAgentApproval::State).is_in([
                "pending",
                "approved",
                "declined",
                "withdrawn",
            ]),
        ))
        .index(
            Index::create()
                .name("space_agent_approval_request_id_member_id_person_id_key")
                .unique()
                .col(SpaceAgentApproval::RequestId)
                .col(SpaceAgentApproval::MemberId)
                .col(SpaceAgentApproval::PersonId),
        )
        .to_owned();
    agent_approval_foreign_keys(&mut table);
    table
}

fn agent_approval_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_agent_approval_tenant_id_request_id_fkey",
            SpaceAgentApproval::Table,
            (SpaceAgentApproval::TenantId, SpaceAgentApproval::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_approval_tenant_id_member_id_fkey",
            SpaceAgentApproval::Table,
            (SpaceAgentApproval::TenantId, SpaceAgentApproval::MemberId),
            Member::Table,
            (Member::TenantId, Member::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_approval_tenant_id_person_id_fkey",
            SpaceAgentApproval::Table,
            (SpaceAgentApproval::TenantId, SpaceAgentApproval::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_agent_approval_tenant_id_decided_by_fkey",
            SpaceAgentApproval::Table,
            (SpaceAgentApproval::TenantId, SpaceAgentApproval::DecidedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn request_columns(table: &mut TableCreateStatement) {
    table
        .col(text_null(SpacePersonRequest::HostKind))
        .col(json_binary_null(SpacePersonRequest::HostTarget))
        .col(text_null(SpacePersonRequest::HostTargetKind))
        .col(json_binary_null(SpacePersonRequest::HostWords))
        .col(big_integer(SpacePersonRequest::TargetVersion).default(1))
        .check((
            "space_person_request_target_version_check",
            Expr::col(SpacePersonRequest::TargetVersion).gte(1),
        ))
        .col(boolean(SpacePersonRequest::Blocking).default(false))
        .col(boolean(SpacePersonRequest::WordsRemoved).default(false))
        .col(boolean(SpacePersonRequest::WordsRemovedNoticePending).default(false))
        .col(timestamp_with_time_zone_null(
            SpacePersonRequest::IfNoAnswerAt,
        ))
        .col(json_binary_null(SpacePersonRequest::Options))
        .col(json_binary_null(SpacePersonRequest::Values))
        .col(json_binary_null(SpacePersonRequest::Details))
        .col(timestamp_with_time_zone_null(
            SpacePersonRequest::AcknowledgedFor,
        ))
        .col(uuid_null(SpacePersonRequest::AcknowledgedDecisionId))
        .col(uuid_null(SpacePersonRequest::DecisionId))
        .col(uuid_null(SpacePersonRequest::ResolutionOptionId))
        .col(uuid_null(SpacePersonRequest::TakeOptionId))
        .col(timestamp_with_time_zone_null(
            SpacePersonRequest::TakeEndedAt,
        ))
        .col(timestamp_with_time_zone_null(
            SpacePersonRequest::PickedUpAt,
        ))
        .col(timestamp_with_time_zone_null(
            SpacePersonRequest::RemindedAt,
        ));
    request_text_columns(table);
    request_resolution_columns(table);
    request_opening_columns(table);
}

fn request_opening_columns(table: &mut TableCreateStatement) {
    table
        .col(uuid_null(SpacePersonRequest::OpenedBy))
        .col(timestamp_with_time_zone_null(SpacePersonRequest::OpenedAt))
        .col(uuid_null(SpacePersonRequest::OpeningId))
        .check((
            "space_person_request_opened_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::OpenedBy).is_null())
                        .add(Expr::col(SpacePersonRequest::OpenedAt).is_null())
                        .add(Expr::col(SpacePersonRequest::OpeningId).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::OpenedBy).is_not_null())
                        .add(Expr::col(SpacePersonRequest::OpenedAt).is_not_null()),
                ),
        ))
        .foreign_key(&mut composite_fk(
            "space_person_request_tenant_id_opened_by_fkey",
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::OpenedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn request_resolution_columns(table: &mut TableCreateStatement) {
    table
        .col(text_null(SpacePersonRequest::DecidedChannel))
        .check((
            "space_person_request_decided_channel_check",
            Expr::col(SpacePersonRequest::DecidedChannel).is_in([
                "web",
                "cli",
                "cli_token",
                "relay",
                "step_up",
            ]),
        ))
        .col(text_null(SpacePersonRequest::ResolutionDecision))
        .check((
            "space_person_request_resolution_decision_check",
            Expr::col(SpacePersonRequest::ResolutionDecision).is_in([
                "accept_task",
                "answer_request",
                "approve_request",
                "approve_goal",
                "decline_goal",
                "confirm_goal",
                "decline_agent",
                "decline_request",
                "decline_task",
                "answer_goal",
                "accept_goal",
                "not_yet_goal",
                "ok_agent",
                "return_task",
            ]),
        ));
    request_resolution_text(table);
}

fn request_resolution_text(table: &mut TableCreateStatement) {
    table
        .col(text_null(SpacePersonRequest::ResolutionText))
        .check((
            "space_person_request_resolution_text_check",
            request_resolution_text_check(),
        ));
}

fn request_resolution_text_check() -> Cond {
    Cond::any()
        .add(Expr::col(SpacePersonRequest::ResolutionText).is_null())
        .add(
            Cond::all()
                .add(
                    Expr::col(SpacePersonRequest::ResolutionDecision)
                        .is_in(["decline_request", "decline_goal"]),
                )
                .add(length(SpacePersonRequest::ResolutionText).between(1, TEXT_CEILING)),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::ResolutionDecision).eq("answer_request"))
                .add(length(SpacePersonRequest::ResolutionText).between(1, TEXT_CEILING)),
        )
        .add(
            Cond::all()
                .add(
                    Expr::col(SpacePersonRequest::ResolutionDecision)
                        .is_in(["not_yet_goal", "answer_goal"]),
                )
                .add(length(SpacePersonRequest::ResolutionText).between(1, TEXT_CEILING)),
        )
        .add(
            Cond::all()
                .add(Expr::col(SpacePersonRequest::ResolutionDecision).eq("approve_request"))
                .add(Expr::col(SpacePersonRequest::DecidedBy).is_null())
                .add(length(SpacePersonRequest::ResolutionText).between(1, TEXT_CEILING)),
        )
}

fn request_hold() -> TableCreateStatement {
    let mut table = Table::create()
        .table(SpaceRequestHold::Table)
        .col(uuid(SpaceRequestHold::Id).primary_key())
        .col(uuid(SpaceRequestHold::TenantId))
        .col(uuid_null(SpaceRequestHold::SpaceId))
        .col(uuid(SpaceRequestHold::RequestId))
        .col(uuid(SpaceRequestHold::HolderPersonId))
        .col(uuid_null(SpaceRequestHold::OptionId))
        .col(uuid_null(SpaceRequestHold::DecisionId))
        .col(text(SpaceRequestHold::Kind))
        .check((
            "space_request_hold_kind_check",
            Expr::col(SpaceRequestHold::Kind).is_in(["pick", "not_me"]),
        ))
        .col(text(SpaceRequestHold::Channel))
        .check((
            "space_request_hold_channel_check",
            Expr::col(SpaceRequestHold::Channel).is_in(["web"]),
        ))
        .col(text(SpaceRequestHold::State))
        .check((
            "space_request_hold_state_check",
            Expr::col(SpaceRequestHold::State).is_in(["held", "settled", "taken_back", "beaten"]),
        ))
        .col(timestamp_with_time_zone(SpaceRequestHold::DeadlineAt))
        .col(uuid_null(SpaceRequestHold::BeatenBy))
        .col(text_null(SpaceRequestHold::BeatenChannel))
        .check((
            "space_request_hold_beaten_channel_check",
            Expr::col(SpaceRequestHold::BeatenChannel).is_in(["web", "cli", "cli_token", "relay"]),
        ))
        .col(timestamp_with_time_zone_null(SpaceRequestHold::BeatenAt))
        .col(timestamp_with_time_zone(SpaceRequestHold::CreatedAt))
        .col(timestamp_with_time_zone(SpaceRequestHold::AppCreatedAt))
        .col(big_integer(SpaceRequestHold::ResumeLeaseMs))
        .col(timestamp_with_time_zone(SpaceRequestHold::UpdatedAt))
        .to_owned();
    table.check(("space_request_hold_shape_check", request_hold_shape()));
    request_hold_foreign_keys(&mut table);
    table
}

fn request_hold_shape() -> Condition {
    use SpaceRequestHold as H;
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(H::Kind).eq("pick"))
                .add(Expr::col(H::OptionId).is_not_null())
                .add(
                    Cond::any()
                        .add(Expr::col(H::DecisionId).is_null())
                        .add(Expr::col(H::State).eq("beaten")),
                ),
        )
        .add(
            Cond::all()
                .add(Expr::col(H::Kind).eq("not_me"))
                .add(Expr::col(H::OptionId).is_null())
                .add(Expr::col(H::DecisionId).is_not_null())
                .add(Expr::col(H::BeatenBy).is_null()),
        )
}

async fn create_hold_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_index(
            Index::create()
                .name("space_request_hold_request_id_key")
                .table(SpaceRequestHold::Table)
                .col(SpaceRequestHold::RequestId)
                .unique()
                .and_where(Expr::col(SpaceRequestHold::State).eq("held"))
                .to_owned(),
        )
        .await?;
    manager
        .create_index(index(
            "space_request_hold_state_deadline_at_id_idx",
            SpaceRequestHold::Table,
            [
                SpaceRequestHold::State,
                SpaceRequestHold::DeadlineAt,
                SpaceRequestHold::Id,
            ],
        ))
        .await?;
    manager
        .create_index(index(
            "space_request_hold_request_id_idx",
            SpaceRequestHold::Table,
            [SpaceRequestHold::RequestId],
        ))
        .await
}

async fn create_attachment_spans(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(attachment_span()).await?;
    manager
        .create_index(index(
            "space_request_attachment_span_req_idx",
            SpaceRequestAttachmentSpan::Table,
            [
                SpaceRequestAttachmentSpan::TenantId,
                SpaceRequestAttachmentSpan::RequestId,
                SpaceRequestAttachmentSpan::SpaceId,
            ],
        ))
        .await
}

fn attachment_span() -> TableCreateStatement {
    use SpaceRequestAttachmentSpan as Span;

    Table::create()
        .table(Span::Table)
        .col(uuid(Span::Id).primary_key())
        .col(uuid(Span::TenantId))
        .col(uuid(Span::RequestId))
        .col(uuid(Span::SpaceId))
        .col(timestamp_with_time_zone(Span::AttachedAt))
        .col(timestamp_with_time_zone_null(Span::DetachedAt))
        .col(timestamp_with_time_zone(Span::DbAttachedAt))
        .col(timestamp_with_time_zone_null(Span::DbDetachedAt))
        .check((
            "space_request_attachment_span_end_times_check",
            Expr::col(Span::DetachedAt)
                .is_null()
                .eq(Expr::col(Span::DbDetachedAt).is_null()),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("space_request_attachment_span_tenant_id_fkey")
                .from(Span::Table, Span::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut composite_fk(
            "space_request_attachment_span_tenant_id_request_id_fkey",
            Span::Table,
            (Span::TenantId, Span::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_attachment_span_tenant_id_space_id_fkey",
            Span::Table,
            (Span::TenantId, Span::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

fn request_hold_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(&mut composite_fk(
            "space_request_hold_tenant_id_space_id_fkey",
            SpaceRequestHold::Table,
            (SpaceRequestHold::TenantId, SpaceRequestHold::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_hold_tenant_id_request_id_fkey",
            SpaceRequestHold::Table,
            (SpaceRequestHold::TenantId, SpaceRequestHold::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_hold_tenant_id_holder_person_id_fkey",
            SpaceRequestHold::Table,
            (SpaceRequestHold::TenantId, SpaceRequestHold::HolderPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_hold_tenant_id_beaten_by_fkey",
            SpaceRequestHold::Table,
            (SpaceRequestHold::TenantId, SpaceRequestHold::BeatenBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn blocked_goal_check(table: &mut TableCreateStatement) {
    table.check((
        "space_person_request_blocked_goal_check",
        Cond::any()
            .add(Expr::col(SpacePersonRequest::Kind).ne("blocked_goal"))
            .add(
                Cond::all()
                    .add(Expr::col(SpacePersonRequest::GoalId).is_not_null())
                    .add(Expr::col(SpacePersonRequest::SpaceId).is_not_null())
                    .add(Expr::col(SpacePersonRequest::Blocking).eq(true)),
            ),
    ));
}

fn request_checks(table: &mut TableCreateStatement) {
    blocked_goal_check(table);
    table
        .check((
            "space_person_request_cause_check",
            Expr::col(SpacePersonRequest::Cause)
                .is_null()
                .or(length(SpacePersonRequest::Cause).between(1, 100)),
        ))
        .check((
            "space_person_request_kind_check",
            Expr::col(SpacePersonRequest::Kind).is_in([
                "knowledge",
                "agent_join",
                "question",
                "approval",
                "result",
                "goal_proposal",
                "goal_change",
                "achievement",
                "blocked_goal",
                "ownership",
            ]),
        ))
        .check((
            "space_person_request_host_target_kind_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::HostTargetKind).is_null())
                        .add(Expr::col(SpacePersonRequest::HostTarget).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::HostTargetKind).is_not_null())
                        .add(Expr::col(SpacePersonRequest::HostTarget).is_not_null())
                        .add(length(SpacePersonRequest::HostTargetKind).between(1, 64)),
                ),
        ))
        .check((
            "space_person_request_host_words_check",
            Expr::col(SpacePersonRequest::HostWords)
                .is_null()
                .or(Expr::col(SpacePersonRequest::HostKind).is_not_null()),
        ))
        .check((
            "space_person_request_result_check",
            Cond::any()
                .add(Expr::col(SpacePersonRequest::Kind).ne("result"))
                .add(
                    Cond::all()
                        .add(Expr::col(SpacePersonRequest::FromTaskId).is_not_null())
                        .add(Expr::col(SpacePersonRequest::SpaceId).is_not_null())
                        .add(Expr::col(SpacePersonRequest::Blocking).eq(false)),
                ),
        ));
    goal_request_check(table);
}

fn request_text_columns(table: &mut TableCreateStatement) {
    table.col(text(SpacePersonRequest::TextFolded).default(""));
    table.col(text_null(SpacePersonRequest::Prompt)).check((
        "space_person_request_prompt_check",
        Expr::col(SpacePersonRequest::Prompt)
            .is_null()
            .or(length(SpacePersonRequest::Prompt).between(1, TEXT_CEILING)),
    ));
    table.col(text_null(SpacePersonRequest::Why)).check((
        "space_person_request_why_check",
        Expr::col(SpacePersonRequest::Why)
            .is_null()
            .or(length(SpacePersonRequest::Why).between(1, LINE_CEILING)),
    ));
    table.col(text_null(SpacePersonRequest::Meanwhile)).check((
        "space_person_request_meanwhile_check",
        Expr::col(SpacePersonRequest::Meanwhile)
            .is_null()
            .or(length(SpacePersonRequest::Meanwhile).between(1, LINE_CEILING)),
    ));
    table
        .col(text_null(SpacePersonRequest::IfNoAnswerText))
        .check((
            "space_person_request_if_no_answer_text_check",
            Expr::col(SpacePersonRequest::IfNoAnswerText)
                .is_null()
                .or(length(SpacePersonRequest::IfNoAnswerText).between(1, LINE_CEILING)),
        ));
    table
        .col(text_null(SpacePersonRequest::DecidedDevice))
        .check((
            "space_person_request_decided_device_check",
            Expr::col(SpacePersonRequest::DecidedDevice)
                .is_null()
                .or(length(SpacePersonRequest::DecidedDevice).between(1, INDEXED_LINE_CEILING)),
        ))
        .col(text_null(SpacePersonRequest::DecidedTool))
        .check((
            "space_person_request_decided_tool_check",
            Expr::col(SpacePersonRequest::DecidedTool)
                .is_null()
                .or(length(SpacePersonRequest::DecidedTool).between(1, INDEXED_LINE_CEILING)),
        ));
}

async fn request_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for definition in [
        index(
            "space_person_request_tenant_task",
            SpacePersonRequest::Table,
            [SpacePersonRequest::TenantId, SpacePersonRequest::FromTaskId],
        ),
        index(
            "space_person_request_from_task_id_status_idx",
            SpacePersonRequest::Table,
            [SpacePersonRequest::FromTaskId, SpacePersonRequest::Status],
        ),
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
        Index::create()
            .name("space_person_request_from_task_id_key")
            .table(SpacePersonRequest::Table)
            .col(SpacePersonRequest::FromTaskId)
            .unique()
            .and_where(
                Expr::col(SpacePersonRequest::Kind)
                    .eq("result")
                    .and(Expr::col(SpacePersonRequest::Status).eq("pending")),
            )
            .to_owned(),
        Index::create()
            .name("space_person_request_status_reminded_at_idx")
            .table(SpacePersonRequest::Table)
            .col(SpacePersonRequest::Id)
            .and_where(
                Expr::col(SpacePersonRequest::Status)
                    .eq("pending")
                    .and(Expr::col(SpacePersonRequest::RemindedAt).is_null()),
            )
            .to_owned(),
    ] {
        manager.create_index(definition).await?;
    }
    words_removed_notice_indexes(manager).await?;
    goal_request_indexes(manager).await?;
    held_edit_indexes(manager).await?;
    arrival_indexes(manager).await
}

async fn words_removed_notice_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_index(
            Index::create()
                .name("space_person_request_tenant_id_requester_agent_id_idx")
                .table(SpacePersonRequest::Table)
                .col(SpacePersonRequest::TenantId)
                .col(SpacePersonRequest::RequesterAgentId)
                .and_where(Expr::col(SpacePersonRequest::WordsRemovedNoticePending).eq(true))
                .to_owned(),
        )
        .await
}

async fn held_edit_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager
        .create_index(index(
            "space_knowledge_proposal_tenant_id_held_edit_by_idx",
            SpaceKnowledgeProposal::Table,
            [
                SpaceKnowledgeProposal::TenantId,
                SpaceKnowledgeProposal::HeldEditBy,
                SpaceKnowledgeProposal::SpaceId,
            ],
        ))
        .await
}

async fn goal_request_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    let one_pending = Index::create()
        .name("space_person_request_goal_id_key")
        .table(SpacePersonRequest::Table)
        .col(SpacePersonRequest::GoalId)
        .unique()
        .and_where(
            Expr::col(SpacePersonRequest::Kind)
                .eq("achievement")
                .and(Expr::col(SpacePersonRequest::Status).eq("pending")),
        )
        .to_owned();
    manager.create_index(one_pending).await?;
    manager
        .create_index(
            Index::create()
                .name("space_person_request_ownership_goal_id_key")
                .table(SpacePersonRequest::Table)
                .col(SpacePersonRequest::GoalId)
                .unique()
                .and_where(
                    Expr::col(SpacePersonRequest::Kind)
                        .eq("ownership")
                        .and(Expr::col(SpacePersonRequest::Status).eq("pending")),
                )
                .to_owned(),
        )
        .await?;
    let latest = index(
        "space_person_request_goal_id_created_at_idx",
        SpacePersonRequest::Table,
        [SpacePersonRequest::GoalId, SpacePersonRequest::CreatedAt],
    );
    manager.create_index(latest).await
}

async fn arrival_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    for definition in [
        index(
            "agent_arrival_tenant_target_seq_idx",
            AgentArrival::Table,
            [
                AgentArrival::TenantId,
                AgentArrival::AgentId,
                AgentArrival::TargetSignInId,
                AgentArrival::TargetSessionKey,
                AgentArrival::Seq,
            ],
        ),
        index(
            "agent_arrival_tenant_agent_seq_idx",
            AgentArrival::Table,
            [
                AgentArrival::TenantId,
                AgentArrival::AgentId,
                AgentArrival::Seq,
            ],
        ),
        // Keep bound filters in the index key so generic Postgres plans can use it.
        index(
            "agent_arrival_pending_source_idx",
            AgentArrival::Table,
            [
                AgentArrival::TenantId,
                AgentArrival::AgentId,
                AgentArrival::Route,
                AgentArrival::Kind,
                AgentArrival::Acknowledged,
                AgentArrival::Seq,
            ],
        )
        .and_where(Expr::col(AgentArrival::SourceId).is_not_null())
        .to_owned(),
        index(
            "agent_arrival_tenant_person_seq_idx",
            AgentArrival::Table,
            [
                AgentArrival::TenantId,
                AgentArrival::PersonId,
                AgentArrival::Seq,
            ],
        ),
        index(
            "agent_arrival_task_id_idx",
            AgentArrival::Table,
            [
                AgentArrival::TenantId,
                AgentArrival::TaskId,
                AgentArrival::Seq,
            ],
        ),
    ] {
        manager.create_index(definition).await?;
    }
    Ok(())
}

fn arrival_counter() -> TableCreateStatement {
    Table::create()
        .table(AgentArrivalCounter::Table)
        .col(uuid(AgentArrivalCounter::TenantId).primary_key())
        .col(big_integer(AgentArrivalCounter::LastSeq))
        .check((
            "agent_arrival_counter_seq_check",
            Expr::col(AgentArrivalCounter::LastSeq).gte(0),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("agent_arrival_counter_tenant_id_fkey")
                .from(AgentArrivalCounter::Table, AgentArrivalCounter::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn arrival() -> TableCreateStatement {
    let mut table = Table::create();
    table
        .table(AgentArrival::Table)
        .col(uuid(AgentArrival::Id).primary_key())
        .col(uuid(AgentArrival::TenantId))
        .col(big_integer(AgentArrival::Seq))
        .col(uuid_null(AgentArrival::SpaceId))
        .col(uuid_null(AgentArrival::AgentId))
        .col(uuid_null(AgentArrival::PersonId))
        .col(text(AgentArrival::Kind))
        .col(text(AgentArrival::Route))
        .col(uuid_null(AgentArrival::RequestId))
        .col(uuid_null(AgentArrival::TaskId))
        .col(uuid_null(AgentArrival::SourceId))
        .col(uuid_null(AgentArrival::ActorPersonId))
        .col(text_null(AgentArrival::NotYetReason))
        .col(big_integer_null(AgentArrival::Version))
        .col(uuid_null(AgentArrival::TargetSignInId))
        .col(text_null(AgentArrival::TargetSessionKey))
        .col(boolean(AgentArrival::Acknowledged).default(false))
        .col(timestamp_with_time_zone(AgentArrival::CreatedAt))
        .check((
            "agent_arrival_not_yet_reason_check",
            length(AgentArrival::NotYetReason).between(1, TEXT_CEILING),
        ))
        .index(
            Index::create()
                .name("agent_arrival_tenant_seq_key")
                .unique()
                .col(AgentArrival::TenantId)
                .col(AgentArrival::Seq),
        );
    arrival_checks_and_keys(&mut table);
    table
}

fn arrival_checks_and_keys(table: &mut TableCreateStatement) {
    arrival_checks(table);
    arrival_foreign_keys(table);
}

fn arrival_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "agent_arrival_seq_check",
            Expr::col(AgentArrival::Seq).gte(1),
        ))
        .check((
            "agent_arrival_kind_check",
            Expr::col(AgentArrival::Kind).is_in(ARRIVAL_KINDS),
        ))
        .check((
            "agent_arrival_version_check",
            Expr::col(AgentArrival::Version)
                .is_null()
                .or(Expr::col(AgentArrival::Version).gte(1)),
        ))
        .check((
            "agent_arrival_target_session_key_check",
            Expr::col(AgentArrival::TargetSessionKey)
                .is_null()
                .or(length(AgentArrival::TargetSessionKey).lte(256)),
        ))
        .check((
            "agent_arrival_audience_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(AgentArrival::Kind).eq("request"))
                        .add(Expr::col(AgentArrival::PersonId).is_not_null())
                        .add(Expr::col(AgentArrival::AgentId).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(AgentArrival::Kind).ne("request"))
                        .add(Expr::col(AgentArrival::AgentId).is_not_null())
                        .add(Expr::col(AgentArrival::PersonId).is_null()),
                ),
        ))
        .check(("agent_arrival_route_check", arrival_route_condition()))
        .check((
            "agent_arrival_acknowledged_check",
            Expr::col(AgentArrival::Acknowledged)
                .eq(false)
                .or(Expr::col(AgentArrival::Route).eq("session"))
                // A session start flags the returns and declines it has named.
                .or(Expr::col(AgentArrival::Kind).is_in(["return", "decline"])),
        ));
}

fn arrival_route_condition() -> Condition {
    let untargeted = Cond::all()
        .add(Expr::col(AgentArrival::TargetSignInId).is_null())
        .add(Expr::col(AgentArrival::TargetSessionKey).is_null());
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(AgentArrival::Route).eq("session"))
                .add(Expr::col(AgentArrival::TargetSignInId).is_not_null())
                .add(Expr::col(AgentArrival::TargetSessionKey).is_not_null())
                .add(Expr::col(AgentArrival::AgentId).is_not_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(AgentArrival::Route).eq("task"))
                .add(Expr::col(AgentArrival::TaskId).is_not_null())
                .add(Expr::col(AgentArrival::AgentId).is_not_null())
                .add(untargeted.clone()),
        )
        .add(
            Cond::all()
                .add(Expr::col(AgentArrival::Route).eq("agent"))
                .add(Expr::col(AgentArrival::AgentId).is_not_null())
                .add(untargeted.clone()),
        )
        .add(
            Cond::all()
                .add(Expr::col(AgentArrival::Route).eq("person"))
                .add(Expr::col(AgentArrival::Kind).eq("request"))
                .add(untargeted),
        )
}

fn arrival_foreign_keys(table: &mut TableCreateStatement) {
    table
        .foreign_key(
            ForeignKey::create()
                .name("agent_arrival_tenant_id_fkey")
                .from(AgentArrival::Table, AgentArrival::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut composite_fk(
            "agent_arrival_tenant_id_space_id_fkey",
            AgentArrival::Table,
            (AgentArrival::TenantId, AgentArrival::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "agent_arrival_tenant_id_request_id_fkey",
            AgentArrival::Table,
            (AgentArrival::TenantId, AgentArrival::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "agent_arrival_tenant_id_task_id_fkey",
            AgentArrival::Table,
            (AgentArrival::TenantId, AgentArrival::TaskId),
            SpaceTask::Table,
            (SpaceTask::TenantId, SpaceTask::Id),
        ))
        .foreign_key(&mut composite_fk(
            "agent_arrival_tenant_id_person_id_fkey",
            AgentArrival::Table,
            (AgentArrival::TenantId, AgentArrival::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "agent_arrival_tenant_id_actor_person_id_fkey",
            AgentArrival::Table,
            (AgentArrival::TenantId, AgentArrival::ActorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn arrival_ack() -> TableCreateStatement {
    Table::create()
        .table(AgentArrivalAck::Table)
        .col(uuid(AgentArrivalAck::Id).primary_key())
        .col(uuid(AgentArrivalAck::TenantId))
        .col(uuid(AgentArrivalAck::AgentId))
        .col(uuid(AgentArrivalAck::SignInId))
        .col(text(AgentArrivalAck::SessionKey))
        .col(big_integer(AgentArrivalAck::SeenSeq))
        .col(big_integer(AgentArrivalAck::RequestFloorSeq))
        .col(uuid_null(AgentArrivalAck::NewsSpaceId))
        .col(timestamp_with_time_zone(AgentArrivalAck::NewsReadAt))
        .col(timestamp_with_time_zone(AgentArrivalAck::CalledAt))
        .col(json_binary_null(AgentArrivalAck::StartNamed))
        .col(timestamp_with_time_zone(AgentArrivalAck::UpdatedAt))
        .col(timestamp_with_time_zone(AgentArrivalAck::CreatedAt))
        .check((
            "agent_arrival_ack_session_key_check",
            length(AgentArrivalAck::SessionKey).lte(256),
        ))
        .check((
            "agent_arrival_ack_seen_seq_check",
            Expr::col(AgentArrivalAck::SeenSeq).gte(0),
        ))
        .check((
            "agent_arrival_ack_request_floor_seq_check",
            Expr::col(AgentArrivalAck::RequestFloorSeq).gte(0),
        ))
        .index(
            Index::create()
                .name("agent_arrival_ack_session_key")
                .unique()
                .col(AgentArrivalAck::TenantId)
                .col(AgentArrivalAck::AgentId)
                .col(AgentArrivalAck::SignInId)
                .col(AgentArrivalAck::SessionKey),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_arrival_ack_tenant_id_fkey")
                .from(AgentArrivalAck::Table, AgentArrivalAck::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn knowledge_proposal_decision_columns(table: &mut TableCreateStatement) {
    use SpaceKnowledgeProposal as Proposal;

    table
        .col(text_null(Proposal::DecidedChannel))
        .check((
            "space_knowledge_proposal_decided_channel_check",
            Expr::col(Proposal::DecidedChannel).is_in([
                "web",
                "cli",
                "cli_token",
                "relay",
                "step_up",
            ]),
        ))
        .col(text_null(Proposal::DecidedDevice))
        .check((
            "space_knowledge_proposal_decided_device_check",
            length(Proposal::DecidedDevice).between(1, INDEXED_LINE_CEILING),
        ))
        .col(text_null(Proposal::DecidedTool))
        .check((
            "space_knowledge_proposal_decided_tool_check",
            length(Proposal::DecidedTool).between(1, INDEXED_LINE_CEILING),
        ));
}

fn knowledge_proposal_decline_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_proposal_reject_reason_check",
            Expr::col(SpaceKnowledgeProposal::RejectReason)
                .is_null()
                .or(length(SpaceKnowledgeProposal::RejectReason).between(1, TEXT_CEILING)),
        ))
        .check((
            "space_knowledge_proposal_decline_reason_check",
            Expr::col(SpaceKnowledgeProposal::DeclineReason)
                .is_null()
                .or(Expr::col(SpaceKnowledgeProposal::DeclineReason).is_in([
                    "duplicate",
                    "not_true",
                    "wrong_place",
                    "not_needed",
                ])),
        ))
        .check((
            "space_knowledge_proposal_status_decline_reason_check",
            Expr::col(SpaceKnowledgeProposal::Status)
                .eq("rejected")
                .or(Expr::col(SpaceKnowledgeProposal::DeclineReason).is_null()),
        ))
        .check((
            "space_knowledge_proposal_decline_duplicate_of_check",
            Cond::any()
                .add(Expr::col(SpaceKnowledgeProposal::DeclineDuplicateOf).is_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledgeProposal::DeclineReason).is_not_null())
                        .add(Expr::col(SpaceKnowledgeProposal::DeclineReason).eq("duplicate")),
                ),
        ));
}

fn knowledge_proposal_state() -> Cond {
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
                        .add(
                            Expr::col(SpaceKnowledgeProposal::Status).is_in(["withdrawn", "stale"]),
                        )
                        .add(Expr::col(SpaceKnowledgeProposal::DecidedBy).is_not_null()),
                )
                .add(Expr::col(SpaceKnowledgeProposal::DecidedAt).is_not_null()),
        )
}

fn request_relay() -> TableCreateStatement {
    use SpaceRequestRelay as R;
    let mut table = Table::create()
        .table(R::Table)
        .col(uuid(R::Id).primary_key())
        .col(uuid(R::TenantId))
        .col(uuid(R::SpaceId))
        .col(uuid_null(R::RequestId))
        .col(uuid_null(R::ProposalId))
        .col(uuid_null(R::KnowledgeId))
        .col(big_integer_null(R::Version))
        .col(uuid_null(R::MappedOptionId))
        .col(text(R::Operation))
        .col(uuid(R::PersonId))
        .col(uuid(R::AgentId))
        .col(uuid(R::SignInId))
        .col(text(R::ToolName))
        .col(text_null(R::ToolVersion))
        .col(text_null(R::VendorCode))
        .col(text(R::VendorName))
        .col(text(R::VendorStrength))
        .col(text(R::Channel))
        .col(text_null(R::Quote))
        .col(uuid_null(R::VoidedBy))
        .col(timestamp_with_time_zone_null(R::VoidedAt))
        .col(timestamp_with_time_zone(R::CreatedAt))
        .col(timestamp_with_time_zone(R::UpdatedAt))
        .index(
            Index::create()
                .name("space_request_relay_tenant_id_id_key")
                .unique()
                .col(R::TenantId)
                .col(R::Id),
        )
        .check((
            "space_request_relay_operation_check",
            Expr::col(R::Operation).is_in(RELAY_OPERATIONS),
        ))
        .check((
            "space_request_relay_vendor_strength_check",
            Expr::col(R::VendorStrength).is_in(["verified", "declared", "self_described"]),
        ))
        .check((
            "space_request_relay_channel_check",
            Expr::col(R::Channel).is_in(["chat_relay", "cli_relay", "form"]),
        ))
        .check(("space_request_relay_quote_check", relay_quote_check()))
        .to_owned();
    request_relay_checks(&mut table);
    request_relay_foreign_keys(&mut table);
    table
}

fn relay_quote_check() -> Cond {
    use SpaceRequestRelay as R;
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(R::Channel).eq("form"))
                .add(Expr::col(R::Quote).is_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(R::Quote).is_not_null())
                .add(length(R::Quote).between(1, TEXT_CEILING)),
        )
}

fn request_relay_foreign_keys(table: &mut TableCreateStatement) {
    use SpaceRequestRelay as R;
    table.foreign_key(&mut composite_fk(
        "space_request_relay_tenant_id_knowledge_id_fkey",
        R::Table,
        (R::TenantId, R::KnowledgeId),
        SpaceKnowledge::Table,
        (SpaceKnowledge::TenantId, SpaceKnowledge::Id),
    ));
    table
        .foreign_key(&mut composite_fk(
            "space_request_relay_tenant_id_space_id_fkey",
            R::Table,
            (R::TenantId, R::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_relay_tenant_id_request_id_fkey",
            R::Table,
            (R::TenantId, R::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_relay_tenant_id_proposal_id_fkey",
            R::Table,
            (R::TenantId, R::ProposalId),
            SpaceKnowledgeProposal::Table,
            (SpaceKnowledgeProposal::TenantId, SpaceKnowledgeProposal::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_relay_tenant_id_person_id_fkey",
            R::Table,
            (R::TenantId, R::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_relay_tenant_id_voided_by_fkey",
            R::Table,
            (R::TenantId, R::VoidedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

async fn create_request_relay(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceRequestRelay as Relay;
    manager.create_table(request_relay()).await?;
    manager
        .create_index(index(
            "space_request_relay_request_id_idx",
            SpaceRequestRelay::Table,
            [SpaceRequestRelay::RequestId],
        ))
        .await?;
    manager
        .create_index(index(
            "space_request_relay_tenant_request_void_idx",
            Relay::Table,
            [Relay::TenantId, Relay::RequestId, Relay::VoidedAt],
        ))
        .await?;
    manager
        .create_index(index(
            "space_request_relay_tenant_person_created_idx",
            Relay::Table,
            [
                Relay::TenantId,
                Relay::PersonId,
                Relay::CreatedAt,
                Relay::Id,
            ],
        ))
        .await
}

async fn create_knowledge_versions(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceKnowledgeVersion as V;
    manager.create_table(knowledge_version()).await?;
    manager
        .create_index(index(
            "space_knowledge_version_tenant_id_path_key_idx",
            V::Table,
            [V::TenantId, V::PathKey],
        ))
        .await?;
    manager
        .create_index(index(
            "space_knowledge_version_tenant_entry_time_idx",
            V::Table,
            [V::TenantId, V::KnowledgeId, V::CreatedAt, V::Version],
        ))
        .await?;
    manager
        .create_index(index(
            "space_knowledge_version_tenant_entry_version_idx",
            V::Table,
            [V::TenantId, V::KnowledgeId, V::Version],
        ))
        .await
}

fn request_relay_checks(table: &mut TableCreateStatement) {
    use SpaceRequestRelay as R;
    table.check((
        "space_request_relay_voided_check",
        Cond::any()
            .add(
                Cond::all()
                    .add(Expr::col(R::VoidedBy).is_null())
                    .add(Expr::col(R::VoidedAt).is_null()),
            )
            .add(
                Cond::all()
                    .add(Expr::col(R::VoidedBy).is_not_null())
                    .add(Expr::col(R::VoidedAt).is_not_null()),
            ),
    ));
    request_relay_target_checks(table);
    table.index(
        Index::create()
            .name("space_request_relay_knowledge_id_version_key")
            .unique()
            .col(R::KnowledgeId)
            .col(R::Version),
    );
}

fn request_relay_target_checks(table: &mut TableCreateStatement) {
    use SpaceRequestRelay as R;
    table.check((
        "space_request_relay_version_check",
        Cond::any()
            .add(
                Cond::all()
                    .add(Expr::col(R::Operation).eq("approve_knowledge"))
                    .add(Expr::col(R::KnowledgeId).is_not_null())
                    .add(Expr::col(R::Version).is_not_null())
                    .add(Expr::col(R::Version).gte(1)),
            )
            .add(
                Cond::all()
                    .add(Expr::col(R::Operation).ne("approve_knowledge"))
                    .add(Expr::col(R::KnowledgeId).is_null())
                    .add(Expr::col(R::Version).is_null()),
            ),
    ));
    let knowledge = || Expr::col(R::Operation).is_in(["decline_knowledge", "approve_knowledge"]);
    table.check((
        "space_request_relay_proposal_check",
        Cond::any()
            .add(
                Cond::all()
                    .add(knowledge())
                    .add(Expr::col(R::ProposalId).is_not_null()),
            )
            .add(
                Cond::all()
                    .add(knowledge().not())
                    .add(Expr::col(R::ProposalId).is_null()),
            ),
    ));
    table.check((
        "space_request_relay_mapped_option_check",
        Cond::any()
            .add(Expr::col(R::MappedOptionId).is_null())
            .add(Expr::col(R::Operation).eq("answer_request")),
    ));
    table.check((
        "space_request_relay_request_id_check",
        Cond::any()
            .add(Expr::col(R::RequestId).is_not_null())
            .add(Expr::col(R::Operation).is_in([
                "accept_task",
                "return_task",
                "decline_task",
                "up_to_date_knowledge",
            ])),
    ));
}

async fn create_step_up(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceStepUp as S;
    let table = Table::create()
        .table(S::Table)
        .col(uuid(S::Id).primary_key())
        .col(uuid(S::TenantId))
        .col(uuid_null(S::RequestId))
        .col(uuid_null(S::GoalId))
        .col(uuid(S::SessionId))
        .col(text(S::Decision))
        .col(uuid_null(S::ProposalId))
        .col(text_null(S::ProposalHash))
        .col(big_integer_null(S::GoalVersion))
        .col(timestamp_with_time_zone(S::ExpiresAt))
        .col(timestamp_with_time_zone_null(S::SpentAt))
        .col(timestamp_with_time_zone(S::CreatedAt))
        .check((
            "space_step_up_decision_check",
            Expr::col(S::Decision).is_in(["approve", "confirm"]),
        ))
        .check(("space_step_up_proposal_check", step_up_target_check()))
        .check(("space_step_up_target_check", step_up_subject_check()))
        .check((
            "space_step_up_proposal_hash_check",
            length(S::ProposalHash).between(1, 256),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("space_step_up_tenant_id_fkey")
                .from(S::Table, S::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut composite_fk(
            "space_step_up_tenant_id_request_id_fkey",
            S::Table,
            (S::TenantId, S::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_step_up_tenant_id_proposal_id_fkey",
            S::Table,
            (S::TenantId, S::ProposalId),
            SpaceKnowledgeProposal::Table,
            (SpaceKnowledgeProposal::TenantId, SpaceKnowledgeProposal::Id),
        ))
        .to_owned();
    let mut table = table;
    table.foreign_key(&mut composite_fk(
        "space_step_up_tenant_id_goal_id_fkey",
        S::Table,
        (S::TenantId, S::GoalId),
        SpaceGoal::Table,
        (SpaceGoal::TenantId, SpaceGoal::Id),
    ));
    manager.create_table(table).await?;
    create_step_up_indexes(manager).await
}

fn step_up_subject_check() -> Cond {
    use SpaceStepUp as S;
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(S::RequestId).is_not_null())
                .add(Expr::col(S::GoalId).is_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(S::Decision).eq("confirm"))
                .add(Expr::col(S::RequestId).is_null())
                .add(Expr::col(S::GoalId).is_not_null()),
        )
}

fn step_up_target_check() -> Cond {
    use SpaceStepUp as S;
    Cond::any()
        .add(
            Cond::all()
                .add(Expr::col(S::Decision).eq("approve"))
                .add(Expr::col(S::ProposalId).is_not_null())
                .add(Expr::col(S::ProposalHash).is_not_null())
                .add(Expr::col(S::GoalVersion).is_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(S::Decision).eq("confirm"))
                .add(Expr::col(S::ProposalId).is_null())
                .add(Expr::col(S::ProposalHash).is_null())
                .add(Expr::col(S::GoalVersion).is_null()),
        )
        .add(
            Cond::all()
                .add(Expr::col(S::Decision).eq("approve"))
                .add(Expr::col(S::ProposalId).is_null())
                .add(Expr::col(S::GoalVersion).gte(1)),
        )
}

async fn create_step_up_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceStepUp as S;
    manager
        .create_index(index(
            "space_step_up_session_id_goal_id_idx",
            S::Table,
            [S::SessionId, S::GoalId],
        ))
        .await?;
    manager
        .create_index(index(
            "space_step_up_session_id_request_id_idx",
            S::Table,
            [S::SessionId, S::RequestId],
        ))
        .await?;
    manager
        .create_index(index(
            "space_step_up_expires_at_idx",
            S::Table,
            [S::ExpiresAt],
        ))
        .await
}

async fn create_request_opener(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceRequestOpener as O;
    let table = Table::create()
        .table(O::Table)
        .col(uuid(O::RequestId))
        .col(uuid(O::PersonId))
        .col(uuid(O::TenantId))
        .col(text_null(O::ToolName))
        .col(json_binary_null(O::Edit))
        .col(timestamp_with_time_zone(O::SentAt))
        .primary_key(
            Index::create()
                .name("space_request_opener_pkey")
                .col(O::RequestId)
                .col(O::PersonId),
        )
        .check((
            "space_request_opener_tool_name_check",
            Expr::col(O::ToolName)
                .is_null()
                .or(length(O::ToolName).between(1, INDEXED_LINE_CEILING)),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("space_request_opener_tenant_id_fkey")
                .from(O::Table, O::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut composite_fk(
            "space_request_opener_tenant_id_request_id_fkey",
            O::Table,
            (O::TenantId, O::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_request_opener_tenant_id_person_id_fkey",
            O::Table,
            (O::TenantId, O::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned();
    manager.create_table(table).await?;
    manager
        .create_index(index(
            "space_request_opener_sent_at_idx",
            O::Table,
            [O::SentAt],
        ))
        .await?;
    Ok(())
}

fn request_reason_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_person_request_reason_code_values_check",
            Expr::col(SpacePersonRequest::ReasonCode)
                .is_null()
                .eq(Expr::col(SpacePersonRequest::ReasonValues).is_null()),
        ))
        .check((
            "space_person_request_reason_code_check",
            length(SpacePersonRequest::ReasonCode).between(1, 100),
        ))
        .check((
            "space_person_request_reason_words_code_check",
            Expr::col(SpacePersonRequest::Reason)
                .is_null()
                .or(Expr::col(SpacePersonRequest::ReasonCode).is_null()),
        ));
}

fn goal_proposal_version() -> TableCreateStatement {
    use SpaceGoalProposalVersion as V;
    Table::create()
        .table(V::Table)
        .col(uuid(V::RequestId))
        .col(big_integer(V::Version))
        .col(uuid(V::TenantId))
        .col(big_integer(V::BaseTermsVersion))
        .col(json_binary_null(V::Draft))
        .col(text_null(V::DropReason))
        .col(text(V::Rationale))
        .col(uuid(V::AuthorPersonId))
        .col(uuid_null(V::AuthorAgentId))
        .col(timestamp_with_time_zone(V::WrittenAt))
        .primary_key(Index::create().col(V::RequestId).col(V::Version))
        .check((
            "space_goal_proposal_version_draft_check",
            Cond::any()
                .add(
                    Cond::all()
                        .add(Expr::col(V::Draft).is_not_null())
                        .add(Expr::col(V::DropReason).is_null()),
                )
                .add(
                    Cond::all()
                        .add(Expr::col(V::Draft).is_null())
                        .add(Expr::col(V::DropReason).is_not_null()),
                ),
        ))
        .check((
            "space_goal_proposal_version_version_check",
            Expr::col(V::Version).gte(1),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_proposal_version_tenant_id_request_id_fkey",
            V::Table,
            (V::TenantId, V::RequestId),
            SpacePersonRequest::Table,
            (SpacePersonRequest::TenantId, SpacePersonRequest::Id),
        ))
        .foreign_key(&mut composite_fk(
            "space_goal_proposal_version_tenant_id_author_person_id_fkey",
            V::Table,
            (V::TenantId, V::AuthorPersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned()
}

async fn create_request_children(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    manager.create_table(request_hold()).await?;
    manager.create_table(goal_proposal_version()).await?;
    Ok(())
}

fn goal_request_check(table: &mut TableCreateStatement) {
    table.check((
        "space_person_request_achievement_check",
        Cond::any()
            .add(Expr::col(SpacePersonRequest::Kind).is_not_in([
                "achievement",
                "ownership",
                "goal_proposal",
                "goal_change",
            ]))
            .add(
                Cond::all()
                    .add(Expr::col(SpacePersonRequest::GoalId).is_not_null())
                    .add(Expr::col(SpacePersonRequest::SpaceId).is_not_null())
                    .add(Expr::col(SpacePersonRequest::Blocking).eq(false)),
            ),
    ));
}
