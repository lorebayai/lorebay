use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, Utc};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, ExprTrait, JoinType,
    QueryFilter, QuerySelect, RelationTrait, Set,
};
use uuid::Uuid;

use crate::domain::space_hold::{Episode, HoldEpisode, HoldEpisodes};
use crate::domain::stored::stored_time;
use crate::entity::{
    member, space_agent_approval as approval, space_hold as hold, space_person_request as request,
    space_request_attachment_span as span,
};
use crate::live_database_now;
use crate::{SpaceHold, Write};

#[derive(Clone, Copy, Debug)]
pub(crate) enum HoldClock {
    Application,
    Database,
}

pub(crate) async fn active_holds<C: ConnectionTrait>(
    connection: &C,
    tenants: impl IntoIterator<Item = Uuid>,
    spaces: impl IntoIterator<Item = Uuid>,
) -> Result<HashMap<(Uuid, Option<Uuid>), hold::Model>, DbErr> {
    let rows = hold::Entity::find()
        .filter(hold::Column::TenantId.is_in(tenants))
        .filter(hold::Column::EndedAt.is_null())
        .filter(
            hold::Column::SpaceId
                .is_null()
                .or(hold::Column::SpaceId.is_in(spaces)),
        )
        .all(connection)
        .await?;
    Ok(rows
        .into_iter()
        .map(|row| ((row.tenant_id, row.space_id), row))
        .collect())
}

pub(crate) async fn active_space_holds<C: ConnectionTrait>(
    connection: &C,
    scopes: impl IntoIterator<Item = (Uuid, Uuid)>,
) -> Result<HashMap<Uuid, SpaceHold>, DbErr> {
    let scopes: BTreeSet<_> = scopes.into_iter().collect();
    if scopes.is_empty() {
        return Ok(HashMap::new());
    }
    let tenants: BTreeSet<_> = scopes.iter().map(|(tenant, _)| *tenant).collect();
    let holds = active_holds(connection, tenants, scopes.iter().map(|(_, space)| *space)).await?;
    Ok(scopes
        .into_iter()
        .filter_map(|(tenant, space)| {
            holds
                .get(&(tenant, None))
                .or_else(|| holds.get(&(tenant, Some(space))))
                .cloned()
                .map(|row| (space, SpaceHold::from(row)))
        })
        .collect())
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
                HoldEpisodes::with_restarts(
                    rows.iter()
                        .filter(|row| {
                            row.tenant_id == tenant && row.space_id.is_none_or(|id| id == space)
                        })
                        .map(|row| HoldEpisode {
                            span: (row.started_at.to_utc(), row.ended_at.map(|at| at.to_utc())),
                            restart: row
                                .db_ended_at
                                .zip(row.restart_lease_ms)
                                .map(|(at, ms)| (at.to_utc(), ms)),
                        })
                        .collect(),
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

async fn attachment_spans<C: ConnectionTrait>(
    connection: &C,
    requests: &[Uuid],
) -> Result<Vec<span::Model>, DbErr> {
    if requests.is_empty() {
        return Ok(Vec::new());
    }
    span::Entity::find()
        .filter(span::Column::RequestId.is_in(requests.iter().copied()))
        .all(connection)
        .await
}
/// Updates attachment windows while the affected requests remain locked.
pub(crate) async fn sync_request_attachments(
    write: &Write<'_>,
    ids: &[Uuid],
) -> anyhow::Result<()> {
    let tx = write.transaction();
    if ids.is_empty() {
        return Ok(());
    }
    let pending = pending_attachments(tx, ids).await?;
    let mut existing = span::Entity::find()
        .filter(span::Column::RequestId.is_in(ids.iter().copied()))
        .filter(span::Column::DetachedAt.is_null())
        .all(tx)
        .await?
        .into_iter()
        .map(|row| ((row.tenant_id, row.request_id, row.space_id), row.id))
        .collect::<HashMap<_, _>>();
    let missing: Vec<_> = pending
        .into_iter()
        .filter(|key| existing.remove(key).is_none())
        .collect();
    if missing.is_empty() && existing.is_empty() {
        return Ok(());
    }
    let now = stored_time(write.clock_millis()?)?;
    let db_now = live_database_now(tx).await?.fixed_offset();
    if !existing.is_empty() {
        span::Entity::update_many()
            .col_expr(span::Column::DetachedAt, now.into())
            .col_expr(span::Column::DbDetachedAt, db_now.into())
            .filter(span::Column::Id.is_in(existing.into_values()))
            .exec(tx)
            .await?;
    }
    if !missing.is_empty() {
        span::Entity::insert_many(missing.into_iter().map(|(tenant, request, space)| {
            span::ActiveModel {
                id: Set(Uuid::now_v7()),
                tenant_id: Set(tenant),
                request_id: Set(request),
                space_id: Set(space),
                attached_at: Set(now),
                db_attached_at: Set(db_now),
                ..Default::default()
            }
        }))
        .exec_without_returning(tx)
        .await?;
    }
    Ok(())
}

pub(crate) async fn pending_attachments(
    tx: &DatabaseTransaction,
    ids: &[Uuid],
) -> Result<BTreeSet<(Uuid, Uuid, Uuid)>, DbErr> {
    if ids.is_empty() {
        return Ok(BTreeSet::new());
    }
    Ok(approval::Entity::find()
        .select_only()
        .columns([approval::Column::TenantId, approval::Column::RequestId])
        .column(member::Column::SpaceId)
        .join(JoinType::InnerJoin, approval::Relation::Member.def())
        .join(
            JoinType::InnerJoin,
            approval::Relation::SpacePersonRequest.def(),
        )
        .filter(approval::Column::RequestId.is_in(ids.iter().copied()))
        .filter(approval::Column::State.eq("pending"))
        .filter(member::Column::State.eq("pending"))
        .filter(
            request::Column::Status
                .eq("pending")
                .and(request::Column::SpaceId.is_null()),
        )
        .distinct()
        .into_tuple()
        .all(tx)
        .await?
        .into_iter()
        .collect())
}

pub(crate) async fn request_hold_episodes(
    tx: &DatabaseTransaction,
    row: &request::Model,
) -> Result<HoldEpisodes, DbErr> {
    let tenant = row.tenant_id;
    if let Some(space) = row.space_id {
        return Ok(
            app_hold_episodes(tx, [(tenant, space)], row.created_at.to_utc())
                .await?
                .remove(&space)
                .unwrap_or_default(),
        );
    }
    let spans = attachment_spans(tx, &[row.id]).await?;
    let history = hold_history(
        tx,
        BTreeSet::from([tenant]),
        spans.iter().map(|span| span.space_id).collect(),
        row.created_at.to_utc(),
        HoldClock::Application,
    )
    .await?;
    Ok(HoldEpisodes::new(
        spans
            .iter()
            .flat_map(|span| {
                space_intervals(&history, tenant, span.space_id, HoldClock::Application).map(
                    |(start, end)| {
                        (
                            Ord::max(start, span.attached_at.to_utc()),
                            match (end, span.detached_at.map(|at| at.to_utc())) {
                                (Some(a), Some(b)) => Some(Ord::min(a, b)),
                                (a, b) => a.or(b),
                            },
                        )
                    },
                )
            })
            .collect(),
    ))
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
