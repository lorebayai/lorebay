use std::collections::BTreeMap;

use lorebay_storage::{ScopeKind, scope_has_tombstone};
use sea_orm::sea_query::{
    Alias, CommonTableExpression, DynIden, Expr, ExprTrait, Func, IntoIden, JoinType, Order, Query,
    SelectStatement, WithClause,
};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbBackend, QueryResult};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::stored::stored_id;
use crate::entity::{event, space, space_agent_file_version as version, space_tenant as tenant};
use crate::events::prefix_edge;
use crate::{FILE_BYTES_FREED, Position, SpaceAccessError};

/// A tenant's held bytes and the committed event position included in the recount.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TenantStorage {
    pub totals: StorageTotals,
    pub through: Position,
}

/// Committed bytes by original person and agent, ordered by their IDs.
#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StorageTotals {
    pub held_bytes: u64,
    pub by_person: Vec<PersonStorage>,
    pub by_agent: Vec<AgentStorage>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonStorage {
    pub person_id: Uuid,
    pub held_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentStorage {
    pub agent_id: Uuid,
    pub person_id: Uuid,
    pub held_bytes: u64,
}

/// Recounts held bytes for a live space in the host's transaction.
pub async fn space_storage_in(
    tx: &DatabaseTransaction,
    tenant: &str,
    space: &str,
) -> Result<StorageTotals, SpaceAccessError> {
    let ids = ScopeIds {
        tenant: stored_id(tenant).ok_or(SpaceAccessError::NotFound)?,
        space: Some(stored_id(space).ok_or(SpaceAccessError::NotFound)?),
    };
    Ok(read_storage(tx, ids).await?.totals)
}

/// Recounts held bytes and the committed event prefix in one statement in the host's transaction.
///
/// On `StalePlan`, roll back and use [crate::retry_stale_plan] around the whole write, run with
/// `run_write` or your own transaction: `write_once` doesn't rerun this, but loops on others.
/// If the attempts are exhausted, answer 503 with `Retry-After: 1`.
pub async fn tenant_storage_in(
    tx: &DatabaseTransaction,
    tenant: &str,
) -> Result<TenantStorage, SpaceAccessError> {
    let ids = ScopeIds {
        tenant: stored_id(tenant).ok_or(SpaceAccessError::NotFound)?,
        space: None,
    };
    read_storage(tx, ids).await
}

const SCOPE: &str = "scope";
const CUT: &str = "cut";
const HELD: &str = "held";
const EDGE: &str = "edge";
const GAP: &str = "has_gap";
const TOTAL: &str = "held_bytes";
const MINIMUM: &str = "minimum_size";
const OBJECTS: &str = "object_count";
const SIZES: &str = "size_count";

#[derive(Clone, Copy)]
struct ScopeIds {
    tenant: Uuid,
    space: Option<Uuid>,
}

async fn read_storage(
    tx: &DatabaseTransaction,
    ids: ScopeIds,
) -> Result<TenantStorage, SpaceAccessError> {
    let backend = tx.get_database_backend();
    let rows = tx.query_all(&storage_query(ids, backend)).await?;
    let first = rows.first().ok_or(SpaceAccessError::NotFound)?;
    let through = if ids.space.is_none() {
        if first.try_get::<bool>("", GAP)? {
            return Err(SpaceAccessError::StalePlan);
        }
        Position {
            xid: first.try_get("", "xid")?,
            seq: first.try_get("", "seq")?,
        }
    } else {
        Position::START
    };
    Ok(TenantStorage {
        totals: summarize(&rows, backend)?,
        through,
    })
}

fn storage_query(ids: ScopeIds, backend: DbBackend) -> SelectStatement {
    let scope = Alias::new(SCOPE);
    let held = Alias::new(HELD);
    let mut query = Query::select();
    query
        .column((held.clone(), version::Column::PersonId))
        .column((held.clone(), version::Column::AgentId));
    for field in [TOTAL, MINIMUM, OBJECTS, SIZES] {
        query.column((held.clone(), Alias::new(field)));
    }
    let mut with = WithClause::new();
    with.cte(storage_cte(SCOPE, live_scope(ids.tenant, ids.space)))
        .cte(storage_cte(HELD, held_versions(ids, backend)));
    if ids.space.is_some() {
        query.from(scope);
    } else {
        let cut = Alias::new(CUT);
        with.cte(storage_cte(EDGE, prefix_edge(backend, Order::Desc)))
            .cte(storage_cte(CUT, event_cut()));
        query
            .from(cut.clone())
            .columns([(cut.clone(), event::Column::Xid), (cut, event::Column::Seq)])
            .expr_as(free_after_cut(backend), Alias::new(GAP));
    }
    query
        .with_cte(with)
        .left_join(held, Expr::val(true))
        .to_owned()
}

fn storage_cte(name: &str, query: SelectStatement) -> CommonTableExpression {
    CommonTableExpression::new()
        .table_name(Alias::new(name))
        .query(query)
        .to_owned()
}

pub(super) fn live_scope(tenant: Uuid, space: Option<Uuid>) -> SelectStatement {
    let tenant_id = Expr::col((tenant::Entity, tenant::Column::Id));
    let mut query = Query::select();
    query
        .expr_as(tenant_id.clone(), tenant::Column::Id)
        .from(tenant::Entity)
        .and_where(tenant_id.clone().eq(tenant))
        .and_where(Expr::col((tenant::Entity, tenant::Column::DeletedAt)).is_null())
        .and_where(scope_has_tombstone(ScopeKind::Tenant, tenant_id.clone()).not());
    if let Some(space_id) = space {
        query
            .join(
                JoinType::InnerJoin,
                space::Entity,
                Expr::col((space::Entity, space::Column::TenantId)).eq(tenant_id),
            )
            .and_where(Expr::col((space::Entity, space::Column::Id)).eq(space_id))
            .and_where(live_space());
    }
    query.to_owned()
}

pub(super) fn live_space() -> Expr {
    scope_has_tombstone(
        ScopeKind::Space,
        Expr::col((space::Entity, space::Column::Id)),
    )
    .not()
}

fn held_versions(ids: ScopeIds, backend: DbBackend) -> SelectStatement {
    use version::Column as V;
    // TODO(#1184): Expose the space's version storage totals.
    let col = |column| Expr::col((version::Entity, column));
    let space_id = Expr::col((space::Entity, space::Column::Id));
    let tenant_id = Expr::col((space::Entity, space::Column::TenantId));
    let sum = Func::sum(col(V::Size));
    let bytes = if backend == DbBackend::Postgres {
        Func::cast_as(sum, Alias::new("text")).into()
    } else {
        Expr::from(sum)
    };
    let mut query = Query::select();
    query
        .columns([
            (version::Entity, V::PersonId),
            (version::Entity, V::AgentId),
        ])
        .expr_as(bytes, Alias::new(TOTAL))
        .expr_as(Func::min(col(V::Size)), Alias::new(MINIMUM))
        .expr_as(Func::count(col(V::Id)), Alias::new(OBJECTS))
        .expr_as(Func::count(col(V::Size)), Alias::new(SIZES))
        .from(Alias::new(SCOPE))
        .join(
            JoinType::InnerJoin,
            space::Entity,
            tenant_id
                .clone()
                .eq(Expr::col((Alias::new(SCOPE), tenant::Column::Id))),
        )
        .join(
            JoinType::InnerJoin,
            version::Entity,
            col(V::TenantId)
                .eq(tenant_id)
                .and(col(V::SpaceId).eq(space_id.clone())),
        )
        .and_where(live_space())
        .and_where(col(V::CompletedAt).is_not_null())
        .and_where(col(V::ErasedAt).is_null())
        .and_where(col(V::RefusedAt).is_null())
        .group_by_col((version::Entity, V::PersonId))
        .group_by_col((version::Entity, V::AgentId));
    if let Some(id) = ids.space {
        query.and_where(space_id.eq(id));
    }
    query.to_owned()
}

fn event_cut() -> SelectStatement {
    use event::Column::{Seq, Xid};
    let edge = Alias::new(EDGE);
    Query::select()
        .column((Alias::new(SCOPE), tenant::Column::Id))
        .expr_as(
            Func::coalesce([
                Expr::col((edge.clone(), Xid)),
                Expr::val(Position::START.xid),
            ]),
            Xid,
        )
        .expr_as(
            Func::coalesce([
                Expr::col((edge.clone(), Seq)),
                Expr::val(Position::START.seq),
            ]),
            Seq,
        )
        .from(Alias::new(SCOPE))
        .left_join(edge, Expr::val(true))
        .to_owned()
}

fn free_after_cut(backend: DbBackend) -> Expr {
    use event::Column as E;
    if backend != DbBackend::Postgres {
        return Expr::val(false);
    }
    let position = |table: DynIden| {
        Expr::tuple([
            Expr::col((table.clone(), E::Xid)),
            Expr::col((table, E::Seq)),
        ])
    };
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(event::Entity)
            .and_where(Expr::col(E::TenantId).eq(Expr::col((Alias::new(CUT), tenant::Column::Id))))
            .and_where(Expr::col(E::Kind).eq(FILE_BYTES_FREED.name))
            .and_where(
                position(event::Entity.into_iden()).gt(position(Alias::new(CUT).into_iden())),
            )
            .to_owned(),
    )
}

fn summarize(rows: &[QueryResult], backend: DbBackend) -> Result<StorageTotals, SpaceAccessError> {
    let mut held_bytes = 0;
    let mut people = BTreeMap::new();
    let mut agents = BTreeMap::new();
    for row in rows {
        let Some(count) = row.try_get::<Option<i64>>("", OBJECTS)? else {
            continue;
        };
        let minimum = row.try_get::<Option<i64>>("", MINIMUM)?;
        if count <= 0 || count != row.try_get::<i64>("", SIZES)? || minimum.is_none_or(|n| n < 0) {
            return Err(anyhow::anyhow!("Invalid stored version sizes").into());
        }
        let person_id = row.try_get::<Uuid>("", "person_id")?;
        let agent_id = row.try_get::<Option<Uuid>>("", "agent_id")?;
        let bytes = decode_size(row, backend)?;
        if bytes == 0 {
            continue;
        }
        add_bytes(&mut held_bytes, bytes)?;
        add_bytes(people.entry(person_id).or_default(), bytes)?;
        if let Some(agent_id) = agent_id {
            add_bytes(agents.entry((agent_id, person_id)).or_default(), bytes)?;
        }
    }
    Ok(StorageTotals {
        held_bytes,
        by_person: people
            .into_iter()
            .map(|(person_id, held_bytes)| PersonStorage {
                person_id,
                held_bytes,
            })
            .collect(),
        by_agent: agents
            .into_iter()
            .map(|((agent_id, person_id), held_bytes)| AgentStorage {
                agent_id,
                person_id,
                held_bytes,
            })
            .collect(),
    })
}

fn decode_size(row: &QueryResult, backend: DbBackend) -> Result<u64, SpaceAccessError> {
    if backend == DbBackend::Postgres {
        row.try_get::<String>("", TOTAL)?
            .parse()
            .map_err(anyhow::Error::from)
    } else {
        u64::try_from(row.try_get::<i64>("", TOTAL)?).map_err(anyhow::Error::from)
    }
    .map_err(SpaceAccessError::from)
}

fn add_bytes(total: &mut u64, bytes: u64) -> Result<(), SpaceAccessError> {
    *total = total
        .checked_add(bytes)
        .ok_or_else(|| anyhow::anyhow!("Held bytes exceed the supported total"))?;
    Ok(())
}
