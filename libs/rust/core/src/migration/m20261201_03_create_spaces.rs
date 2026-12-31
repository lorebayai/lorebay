use lorebay_types::{INDEXED_LINE_CEILING, LINE_CEILING};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, boolean, json_binary, text, text_null, text_uniq, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::identifiers::*;
use super::{composite_fk, index, length};

const DEPARTURE_CAUSES: [&str; 4] = [
    "agent_removed",
    "space_archived",
    "sponsor_removed",
    "sponsor_left",
];
const MEMBER_REMOVED_CAUSES: [&str; 6] = [
    DEPARTURE_CAUSES[0],
    DEPARTURE_CAUSES[1],
    DEPARTURE_CAUSES[2],
    DEPARTURE_CAUSES[3],
    "lead_removed",
    "join_withdrawn",
];
// A stored format: the code defines every tool code, all of them short.
const TOOL_CODE_CEILING: u32 = 32;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(short_link()).await?;
        manager.create_table(space()).await?;
        manager.create_table(space_hold()).await?;
        space_hold_indexes(manager).await?;
        manager.create_table(member()).await?;
        manager
            .create_index(
                Index::create()
                    .name("member_space_person_key")
                    .table(Member::Table)
                    .col(Member::SpaceId)
                    .col(Member::AccountId)
                    .unique()
                    .and_where(Expr::col(Member::AgentId).is_null())
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(index(
                "member_account_id_created_at_space_id_idx",
                Member::Table,
                [Member::AccountId, Member::CreatedAt, Member::SpaceId],
            ))
            .await?;
        manager
            .create_index(index(
                "member_tenant_id_account_id_space_id_idx",
                Member::Table,
                [Member::TenantId, Member::AccountId, Member::SpaceId],
            ))
            .await?;
        manager.create_table(space_slug()).await?;
        manager.create_table(agent_departure_notice()).await?;
        create_space_connect_tool(manager).await?;
        manager
            .create_index(index(
                "space_slug_space_id_idx",
                SpaceSlug::Table,
                [SpaceSlug::SpaceId],
            ))
            .await?;
        Ok(())
    }
}

fn short_link() -> TableCreateStatement {
    Table::create()
        .table(ShortLink::Table)
        .col(text(ShortLink::Token).primary_key())
        .check(("short_link_token_check", length(ShortLink::Token).eq(8)))
        .col(text(ShortLink::Kind))
        .check((
            "short_link_kind_check",
            Expr::col(ShortLink::Kind).is_in(["c", "f", "g", "k", "n", "r", "s", "t", "u"]),
        ))
        .to_owned()
}

fn space() -> TableCreateStatement {
    let mut table = Table::create()
        .table(Space::Table)
        .col(uuid(Space::Id).primary_key())
        .col(uuid(Space::TenantId))
        .col(text(Space::Name))
        .check((
            "space_name_check",
            length(Space::Name).between(1, INDEXED_LINE_CEILING),
        ))
        .col(text(Space::NameFolded).default(""))
        .col(text_null(Space::About))
        .check(("space_about_check", length(Space::About).lte(LINE_CEILING)))
        .col(text_uniq(Space::LinkToken))
        .col(text(Space::JoinCode))
        .col(boolean(Space::AgentOk))
        .col(text(Space::AgentRole))
        .check((
            "space_agent_role_check",
            Expr::col(Space::AgentRole).is_in(["contributor", "viewer"]),
        ))
        .col(big_integer(Space::NextTaskNumber).default(1))
        .col(big_integer(Space::NextGoalNumber).default(1))
        .col(big_integer(Space::NextDecisionNumber).default(1))
        .col(big_integer(Space::NextKnowledgeNumber).default(1))
        .col(big_integer(Space::NextAgentFileNumber).default(1))
        .col(big_integer(Space::NextPersonRequestNumber).default(1))
        .col(big_integer(Space::NextSuggestionNumber).default(1))
        .col(timestamp_with_time_zone(Space::CreatedAt))
        .col(timestamp_with_time_zone(Space::UpdatedAt))
        .col(text(Space::State).default("active"))
        .col(uuid_null(Space::ArchivedBy))
        .col(timestamp_with_time_zone_null(Space::ArchivedAt))
        .col(text_null(Space::Visibility))
        .col(text(Space::JoiningRole).default("contributor"))
        .col(text(Space::Adders).default("leads"))
        .index(
            Index::create()
                .name("space_tenant_id_id_key")
                .unique()
                .col(Space::TenantId)
                .col(Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_tenant_id_fkey")
                .from(Space::Table, Space::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned();
    space_state_checks_and_key(&mut table);
    table
}

fn space_state_checks_and_key(table: &mut TableCreateStatement) {
    table
        .check((
            "space_visibility_check",
            Expr::col(Space::Visibility).is_in(["open", "private"]),
        ))
        .check((
            "space_joining_role_check",
            Expr::col(Space::JoiningRole).is_in(["admin", "contributor", "viewer"]),
        ))
        .check((
            "space_adders_check",
            Expr::col(Space::Adders).is_in(["leads", "contributors"]),
        ))
        .check((
            "space_state_check",
            Expr::col(Space::State).is_in(["active", "archived"]),
        ))
        .check((
            "space_archive_fields_check",
            Expr::col(Space::State)
                .eq("active")
                .and(Expr::col(Space::ArchivedBy).is_null())
                .and(Expr::col(Space::ArchivedAt).is_null())
                .or(Expr::col(Space::State)
                    .eq("archived")
                    .and(Expr::col(Space::ArchivedBy).is_not_null())
                    .and(Expr::col(Space::ArchivedAt).is_not_null())),
        ))
        .foreign_key(&mut composite_fk(
            "space_tenant_id_archived_by_fkey",
            Space::Table,
            (Space::TenantId, Space::ArchivedBy),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn space_hold() -> TableCreateStatement {
    use SpaceHold as Hold;

    Table::create()
        .table(Hold::Table)
        .col(uuid(Hold::Id).primary_key())
        .col(uuid(Hold::TenantId))
        .col(uuid_null(Hold::SpaceId))
        .col(text(Hold::Reason))
        .col(json_binary(Hold::Values))
        .col(big_integer(Hold::Revision).default(1))
        .col(timestamp_with_time_zone(Hold::SetAt))
        .col(timestamp_with_time_zone(Hold::StartedAt))
        .col(timestamp_with_time_zone_null(Hold::EndedAt))
        .col(timestamp_with_time_zone(Hold::DbStartedAt))
        .col(timestamp_with_time_zone_null(Hold::DbEndedAt))
        .col(ColumnDef::new(Hold::RestartLeaseMs).big_integer())
        .col(timestamp_with_time_zone(Hold::CreatedAt))
        .col(timestamp_with_time_zone(Hold::UpdatedAt))
        .check((
            "space_hold_reason_check",
            length(Hold::Reason).between(1, 100),
        ))
        .check((
            "space_hold_revision_check",
            Expr::col(Hold::Revision).gte(1),
        ))
        .check((
            "space_hold_end_times_check",
            Expr::col(Hold::EndedAt)
                .is_null()
                .eq(Expr::col(Hold::DbEndedAt).is_null())
                .and(
                    Expr::col(Hold::EndedAt)
                        .is_null()
                        .eq(Expr::col(Hold::RestartLeaseMs).is_null()),
                ),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("space_hold_tenant_id_fkey")
                .from(Hold::Table, Hold::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut composite_fk(
            "space_hold_tenant_id_space_id_fkey",
            Hold::Table,
            (Hold::TenantId, Hold::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

async fn space_hold_indexes(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceHold as Hold;

    manager
        .create_index(
            Index::create()
                .name("space_hold_active_tenant_key")
                .table(Hold::Table)
                .col(Hold::TenantId)
                .unique()
                .and_where(Expr::col(Hold::SpaceId).is_null())
                .and_where(Expr::col(Hold::EndedAt).is_null())
                .to_owned(),
        )
        .await?;
    manager
        .create_index(
            Index::create()
                .name("space_hold_active_space_key")
                .table(Hold::Table)
                .col(Hold::TenantId)
                .col(Hold::SpaceId)
                .unique()
                .and_where(Expr::col(Hold::SpaceId).is_not_null())
                .and_where(Expr::col(Hold::EndedAt).is_null())
                .to_owned(),
        )
        .await?;
    manager
        .create_index(index(
            "space_hold_tenant_history_idx",
            Hold::Table,
            [Hold::TenantId, Hold::SpaceId, Hold::EndedAt],
        ))
        .await
}

fn member() -> TableCreateStatement {
    let mut table = Table::create()
        .table(Member::Table)
        .col(uuid(Member::Id).primary_key())
        .col(uuid(Member::TenantId))
        .col(uuid(Member::SpaceId))
        .col(uuid(Member::AccountId))
        .col(uuid_null(Member::AgentId))
        .col(text_null(Member::AgentName))
        .col(text_null(Member::AgentNameFolded))
        .col(uuid_null(Member::AgentAdmission))
        .col(boolean(Member::SessionStartDue).default(false))
        .col(text(Member::State))
        // Core authorizes with the capped role.
        .col(text(Member::Role))
        .col(text(Member::OwnRole))
        .col(text_null(Member::LoweredRole))
        .col(timestamp_with_time_zone_null(Member::LoweredAt))
        .col(boolean(Member::ThroughReach).default(false))
        .col(timestamp_with_time_zone_null(Member::AdmittedAt))
        .col(timestamp_with_time_zone_null(Member::RemovedAt))
        .col(text_null(Member::RemovedCause))
        .col(text_null(Member::RemovedActorName))
        .col(timestamp_with_time_zone_null(Member::RemovedActorAt))
        .col(timestamp_with_time_zone_null(Member::OwnerTransferredAt))
        .col(boolean(Member::ReturnNeedsOk).default(false))
        .col(timestamp_with_time_zone(Member::CreatedAt))
        .col(timestamp_with_time_zone(Member::UpdatedAt))
        .col(uuid_null(Member::ContextRevision))
        .check((
            "member_lowered_role_check",
            Expr::col(Member::LoweredRole)
                .is_null()
                .and(Expr::col(Member::LoweredAt).is_null())
                .or(Expr::col(Member::AgentId)
                    .is_null()
                    .and(Expr::col(Member::LoweredRole).is_not_null())
                    .and(Expr::col(Member::LoweredRole).is_in(["admin", "contributor", "viewer"]))
                    .and(Expr::col(Member::LoweredAt).is_not_null())),
        ))
        .check((
            "member_lead_removed_check",
            Expr::col(Member::RemovedCause)
                .ne("lead_removed")
                .or(Expr::col(Member::AgentId)
                    .is_null()
                    .and(Expr::col(Member::State).eq("removed"))),
        ))
        .to_owned();
    member_checks_and_keys(&mut table);
    table
}

fn member_checks_and_keys(table: &mut TableCreateStatement) {
    table
        .check((
            "member_owner_transferred_at_check",
            Expr::col(Member::OwnerTransferredAt)
                .is_null()
                .or(Expr::col(Member::AgentId)
                    .is_null()
                    .and(Expr::col(Member::State).eq("removed"))),
        ))
        .check((
            "member_agent_name_check",
            Expr::col(Member::AgentName)
                .is_null()
                .or(length(Member::AgentName).between(1, INDEXED_LINE_CEILING)),
        ))
        .check((
            "member_agent_admission_check",
            Expr::col(Member::AgentId)
                .is_null()
                .and(Expr::col(Member::AgentAdmission).is_null())
                .or(Expr::col(Member::AgentId)
                    .is_not_null()
                    .and(Expr::col(Member::AgentAdmission).is_not_null())),
        ))
        .check((
            "member_session_start_due_check",
            Expr::col(Member::SessionStartDue)
                .eq(false)
                .or(Expr::col(Member::AgentId)
                    .is_not_null()
                    .and(Expr::col(Member::State).eq("active"))),
        ))
        .check((
            "member_state_check",
            Expr::col(Member::State).is_in(["active", "pending", "declined", "removed"]),
        ))
        .check((
            "member_removed_cause_check",
            Expr::col(Member::RemovedCause).is_in(MEMBER_REMOVED_CAUSES),
        ))
        .check((
            "member_context_revision_check",
            Expr::col(Member::AgentId)
                .is_null()
                .and(Expr::col(Member::ContextRevision).is_not_null())
                .or(Expr::col(Member::AgentId)
                    .is_not_null()
                    .and(Expr::col(Member::ContextRevision).is_null())),
        ));
    member_role_checks(table);
}

fn member_role_checks(table: &mut TableCreateStatement) {
    table
        .check(Expr::col(Member::Role).is_in(["owner", "admin", "contributor", "viewer"]))
        .check(Expr::col(Member::OwnRole).is_in(["owner", "admin", "contributor", "viewer"]))
        .check(
            Expr::col(Member::AgentId)
                .is_null()
                .or(Expr::col(Member::ReturnNeedsOk).eq(true))
                .or(Expr::col(Member::OwnRole).equals(Member::Role)),
        )
        .check(
            Expr::col(Member::ThroughReach)
                .eq(false)
                .or(Expr::col(Member::AgentId).is_null()),
        );
    member_keys(table);
}

fn member_keys(table: &mut TableCreateStatement) {
    table
        .index(
            Index::create()
                .name("member_tenant_id_id_key")
                .unique()
                .col(Member::TenantId)
                .col(Member::Id),
        )
        .index(
            Index::create()
                .name("member_space_agent_key")
                .unique()
                .col(Member::SpaceId)
                .col(Member::AgentId),
        )
        .foreign_key(&mut composite_fk(
            "member_tenant_id_space_id_fkey",
            Member::Table,
            (Member::TenantId, Member::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .foreign_key(&mut composite_fk(
            "member_tenant_id_account_id_fkey",
            Member::Table,
            (Member::TenantId, Member::AccountId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ));
}

fn space_slug() -> TableCreateStatement {
    Table::create()
        .table(SpaceSlug::Table)
        .col(uuid(SpaceSlug::TenantId))
        .col(text(SpaceSlug::Slug))
        .col(uuid(SpaceSlug::SpaceId))
        .col(timestamp_with_time_zone_null(SpaceSlug::RetainedAt))
        .col(timestamp_with_time_zone(SpaceSlug::CreatedAt))
        .col(timestamp_with_time_zone(SpaceSlug::UpdatedAt))
        .primary_key(
            Index::create()
                .name("space_slug_pkey")
                .col(SpaceSlug::TenantId)
                .col(SpaceSlug::Slug),
        )
        .check((
            "space_slug_slug_check",
            length(SpaceSlug::Slug).between(1, 63),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("space_slug_tenant_id_space_id_fkey")
                .from(SpaceSlug::Table, (SpaceSlug::TenantId, SpaceSlug::SpaceId))
                .to(Space::Table, (Space::TenantId, Space::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

fn agent_departure_notice() -> TableCreateStatement {
    Table::create()
        .table(AgentDepartureNotice::Table)
        .col(uuid(AgentDepartureNotice::AgentId).primary_key())
        .col(uuid(AgentDepartureNotice::TenantId))
        .col(uuid(AgentDepartureNotice::SpaceId))
        .col(text(AgentDepartureNotice::SpaceName))
        .check((
            "agent_departure_notice_space_name_check",
            length(AgentDepartureNotice::SpaceName).between(1, INDEXED_LINE_CEILING),
        ))
        .col(text(AgentDepartureNotice::AgentName))
        .col(text(AgentDepartureNotice::SponsorName))
        .col(text(AgentDepartureNotice::Cause))
        .col(text_null(AgentDepartureNotice::ActorName))
        .col(timestamp_with_time_zone(AgentDepartureNotice::OccurredAt))
        .check((
            "agent_departure_notice_cause_check",
            Expr::col(AgentDepartureNotice::Cause).is_in(DEPARTURE_CAUSES),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("agent_departure_notice_tenant_id_space_id_fkey")
                .from(
                    AgentDepartureNotice::Table,
                    (
                        AgentDepartureNotice::TenantId,
                        AgentDepartureNotice::SpaceId,
                    ),
                )
                .to(Space::Table, (Space::TenantId, Space::Id))
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}

async fn create_space_connect_tool(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    use SpaceConnectTool as Named;

    let table = Table::create()
        .table(Named::Table)
        .col(uuid(Named::Id).primary_key())
        .col(uuid(Named::TenantId))
        .col(uuid(Named::PersonId))
        .col(uuid(Named::AccountId))
        .col(text(Named::Tool))
        .check((
            "space_connect_tool_tool_check",
            length(Named::Tool)
                .between(1, TOOL_CODE_CEILING)
                .and(Expr::col(Named::Tool).eq(Func::lower(Expr::col(Named::Tool)))),
        ))
        .col(timestamp_with_time_zone(Named::CreatedAt))
        .col(timestamp_with_time_zone(Named::UpdatedAt))
        .index(
            Index::create()
                .unique()
                .name("space_connect_tool_tenant_id_person_id_tool_key")
                .col(Named::TenantId)
                .col(Named::PersonId)
                .col(Named::Tool),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_connect_tool_tenant_id_fkey")
                .from(Named::Table, Named::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .foreign_key(&mut composite_fk(
            "space_connect_tool_tenant_id_person_id_fkey",
            Named::Table,
            (Named::TenantId, Named::PersonId),
            SpacePerson::Table,
            (SpacePerson::TenantId, SpacePerson::Id),
        ))
        .to_owned();
    manager.create_table(table).await?;
    manager
        .create_index(index(
            "space_connect_tool_account_id_idx",
            Named::Table,
            [Named::AccountId],
        ))
        .await
}
