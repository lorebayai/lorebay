use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, ExprTrait, QueryFilter};
use uuid::Uuid;

use crate::domain::space_hold::{Episode, HoldEpisodes};
use crate::entity::{space_hold as hold, space_request_attachment_span as span};

#[derive(Clone, Copy, Debug)]
pub(crate) enum HoldClock {
    Application,
    Database,
}

pub(super) async fn hold_history<C: ConnectionTrait>(
    connection: &C,
    tenants: BTreeSet<Uuid>,
    spaces: BTreeSet<Uuid>,
    since: DateTime<Utc>,
    clock: HoldClock,
) -> Result<Vec<hold::Model>, DbErr> {
    if spaces.is_empty() {
        return Ok(Vec::new());
    }
    let end = match clock {
        HoldClock::Application => hold::Column::EndedAt,
        HoldClock::Database => hold::Column::DbEndedAt,
    };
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

pub(crate) async fn app_hold_episodes<C: ConnectionTrait>(
    connection: &C,
    scopes: impl IntoIterator<Item = (Uuid, Uuid)>,
    since: DateTime<Utc>,
) -> Result<HashMap<Uuid, HoldEpisodes>, DbErr> {
    let scopes: BTreeSet<_> = scopes.into_iter().collect();
    let rows = hold_history(
        connection,
        scopes.iter().map(|(tenant, _)| *tenant).collect(),
        scopes.iter().map(|(_, space)| *space).collect(),
        since,
        HoldClock::Application,
    )
    .await?;
    Ok(scopes
        .into_iter()
        .map(|(tenant, space)| {
            (
                space,
                HoldEpisodes::new(
                    space_intervals(&rows, tenant, space, HoldClock::Application).collect(),
                ),
            )
        })
        .collect())
}

pub(super) fn space_intervals(
    rows: &[hold::Model],
    tenant: Uuid,
    space: Uuid,
    clock: HoldClock,
) -> impl Iterator<Item = Episode> + '_ {
    rows.iter()
        .filter(move |row| row.tenant_id == tenant && row.space_id.is_none_or(|id| id == space))
        .map(move |row| match clock {
            HoldClock::Application => (row.started_at.to_utc(), row.ended_at.map(|at| at.to_utc())),
            HoldClock::Database => (
                row.db_started_at.to_utc(),
                row.db_ended_at.map(|at| at.to_utc()),
            ),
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
