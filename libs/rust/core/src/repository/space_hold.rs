use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, ExprTrait, QueryFilter};
use uuid::Uuid;

use crate::domain::space_hold::Episode;
use crate::entity::{space_hold as hold, space_request_attachment_span as span};

pub(super) async fn hold_history<C: ConnectionTrait>(
    connection: &C,
    tenants: BTreeSet<Uuid>,
    spaces: BTreeSet<Uuid>,
    since: DateTime<Utc>,
) -> Result<Vec<hold::Model>, DbErr> {
    if spaces.is_empty() {
        return Ok(Vec::new());
    }
    let end = hold::Column::DbEndedAt;
    hold::Entity::find()
        .filter(hold::Column::TenantId.is_in(tenants))
        .filter(
            hold::Column::SpaceId
                .is_null()
                .or(hold::Column::SpaceId.is_in(spaces)),
        )
        .filter(end.is_null().or(end.gt(since)))
        .all(connection)
        .await
}

pub(super) fn space_intervals(
    rows: &[hold::Model],
    tenant: Uuid,
    space: Uuid,
) -> impl Iterator<Item = Episode> + '_ {
    rows.iter()
        .filter(move |row| row.tenant_id == tenant && row.space_id.is_none_or(|id| id == space))
        .map(|row| {
            (
                row.db_started_at.to_utc(),
                row.db_ended_at.map(|at| at.to_utc()),
            )
        })
}

pub(crate) async fn delete_hold_history<C: ConnectionTrait>(
    connection: &C,
    tenant: Uuid,
) -> Result<(), DbErr> {
    span::Entity::delete_many()
        .filter(span::Column::TenantId.eq(tenant))
        .exec(connection)
        .await?;
    hold::Entity::delete_many()
        .filter(hold::Column::TenantId.eq(tenant))
        .exec(connection)
        .await?;
    Ok(())
}
