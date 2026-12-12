use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(AgentDepartureNotice::Table)
                    .col(uuid(AgentDepartureNotice::AgentId).primary_key())
                    .col(uuid(AgentDepartureNotice::TenantId))
                    .col(uuid(AgentDepartureNotice::SpaceId))
                    .col(text(AgentDepartureNotice::SpaceName))
                    .col(text(AgentDepartureNotice::AgentName))
                    .col(text(AgentDepartureNotice::SponsorName))
                    .col(text(AgentDepartureNotice::Cause))
                    .col(text_null(AgentDepartureNotice::ActorName))
                    .col(timestamp_with_time_zone(AgentDepartureNotice::OccurredAt))
                    .check((
                        "agent_departure_notice_cause_check",
                        Expr::col(AgentDepartureNotice::Cause).is_in(CAUSES),
                    ))
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Member::Table)
                    .add_column(
                        text_null(Member::RemovedCause)
                            .check(Expr::col(Member::RemovedCause).is_in(CAUSES)),
                    )
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Member::Table)
                    .add_column(text_null(Member::RemovedActorName))
                    .to_owned(),
            )
            .await?;
        manager
            .alter_table(
                Table::alter()
                    .table(Member::Table)
                    .add_column(timestamp_with_time_zone_null(Member::RemovedAt))
                    .to_owned(),
            )
            .await
    }
}

const CAUSES: [&str; 3] = ["agent_removed", "sponsor_removed", "sponsor_left"];

#[derive(DeriveIden)]
enum AgentDepartureNotice {
    ActorName,
    AgentId,
    AgentName,
    Cause,
    OccurredAt,
    SpaceId,
    SpaceName,
    SponsorName,
    Table,
    TenantId,
}

#[derive(DeriveIden)]
enum Member {
    RemovedActorName,
    RemovedAt,
    RemovedCause,
    Table,
}
