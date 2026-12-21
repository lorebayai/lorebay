use std::collections::{BinaryHeap, HashMap};
use std::vec::IntoIter;

use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, Func, JoinType};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    Select,
};
use uuid::Uuid;

use super::feed::{FeedError, FeedFilters, FeedIdentity, FeedKey};
use super::grouping::LIVE_INSTANCE;
use crate::domain::space_access::{READ_ROLES, check_space, read_operation_allowed};
use crate::domain::stored::require_stored_id;
use crate::entity::{change_card as card, indexed_change as change, space};
use crate::operation::OperationAccess;
use crate::repository::{current_identity_query, reader_active_spaces};
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

const BATCH: u64 = 128;
use card::Column as D;
use change::Column as C;

pub(super) struct FeedSpace {
    pub identity: FeedIdentity,
    pub token: String,
}

pub(super) async fn feed_spaces(
    handle: OperationHandle<'_>,
    state: &LibraryState,
    caller: &Caller,
    tenant: Uuid,
    slug: Option<&str>,
) -> Result<Vec<FeedSpace>, FeedError> {
    let tx = handle.transaction();
    let explicit = slug.is_some();
    let identity = current_identity_query()
        .column(space::Column::LinkToken)
        .filter(space::Column::TenantId.eq(tenant));
    let query = if let Some(slug) = slug {
        let authorized =
            check_space(OperationAccess::Read(handle), caller, slug, READ_ROLES).await?;
        identity.filter(space::Column::Id.eq(authorized.space.id))
    } else {
        identity.filter(
            space::Column::Id
                .in_subquery(reader_active_spaces(require_stored_id(caller.person_id())?)),
        )
    };
    let mut spaces = Vec::new();
    for (id, name, slug, token) in query
        .into_tuple::<(Uuid, String, String, String)>()
        .all(tx)
        .await?
    {
        if explicit
            || read_operation_allowed(tx, state, caller, CallTarget::Space(&slug), "list_feed")
                .await?
        {
            spaces.push(FeedSpace {
                identity: FeedIdentity { id, slug, name },
                token,
            });
        }
    }
    Ok(spaces)
}

pub(super) struct Selection {
    pub total: usize,
    pub requested: Option<HashMap<Uuid, Vec<Uuid>>>,
    heap: BinaryHeap<(FeedKey, usize)>,
    spaces: Vec<IntoIter<FeedKey>>,
}

impl Selection {
    pub async fn read(
        tx: &DatabaseTransaction,
        tenant: Uuid,
        spaces: &[FeedSpace],
        filters: &FeedFilters,
        boundary: Option<FeedKey>,
    ) -> Result<Self, DbErr> {
        let requested = requested_cards(tx, tenant, filters).await?;
        let mut selection = Self {
            total: 0,
            requested,
            heap: BinaryHeap::new(),
            spaces: Vec::new(),
        };
        for space in spaces {
            let query = eligible(tenant, filters).filter(C::SpaceId.eq(space.identity.id));
            let ranked = rank_space(tx, query, selection.requested.as_ref(), filters.since).await?;
            selection.total += ranked.len();
            let mut keys = ranked
                .into_iter()
                .filter(|key| boundary.is_none_or(|bound| *key < bound))
                .collect::<Vec<_>>();
            keys.sort_unstable_by(|a, b| b.cmp(a));
            let mut keys = keys.into_iter();
            if let Some(key) = keys.next() {
                selection.heap.push((key, selection.spaces.len()));
                selection.spaces.push(keys);
            }
        }
        Ok(selection)
    }
}

impl Iterator for Selection {
    type Item = FeedKey;

    fn next(&mut self) -> Option<FeedKey> {
        let (key, space) = self.heap.pop()?;
        if let Some(next) = self.spaces[space].next() {
            self.heap.push((next, space));
        }
        Some(key)
    }
}

async fn requested_cards(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    filters: &FeedFilters,
) -> Result<Option<HashMap<Uuid, Vec<Uuid>>>, DbErr> {
    let Some(ids) = filters.cards.as_ref() else {
        return Ok(None);
    };
    let mut requested = HashMap::<_, Vec<_>>::new();
    for (id, merged) in card::Entity::find()
        .select_only()
        .columns([D::Id, D::MergedInto])
        .filter(D::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(D::TenantId.eq(tenant))
        .filter(D::Id.is_in(ids.iter().copied()))
        .order_by_asc(D::Id)
        .into_tuple::<(Uuid, Option<Uuid>)>()
        .all(tx)
        .await?
    {
        requested.entry(merged.unwrap_or(id)).or_default().push(id);
    }
    Ok(Some(requested))
}

pub(super) fn resolved_card() -> Expr {
    Expr::expr(Func::coalesce([
        Expr::col((card::Entity, D::MergedInto)),
        Expr::col((change::Entity, C::CardId)),
    ]))
}

pub(super) fn eligible(tenant: Uuid, filters: &FeedFilters) -> Select<change::Entity> {
    let mut query = change::Entity::find()
        .join(
            JoinType::InnerJoin,
            change::Entity::belongs_to(card::Entity)
                .from((C::InstanceNumber, C::CardId))
                .to((D::InstanceNumber, D::Id))
                .into(),
        )
        .filter(C::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(C::TenantId.eq(tenant));
    for (kind, column) in [
        (ScopeKind::Tenant, C::TenantId),
        (ScopeKind::Space, C::SpaceId),
        (ScopeKind::Record, C::RecordId),
        (ScopeKind::Record, C::OutermostId),
        (ScopeKind::Version, C::VersionId),
    ] {
        query = query.filter(
            Expr::exists(non_removal_tombstones(
                kind,
                Expr::col((change::Entity, column)),
            ))
            .not(),
        );
    }
    if let Some(agent) = filters.agent {
        query = query.filter(C::ActorAgentId.eq(agent));
    }
    if let Some(person) = filters.person {
        query = query.filter(C::ActorPersonId.eq(person));
    }
    if !filters.kinds.is_empty() {
        query = query.filter(C::Kind.is_in(filters.kinds.iter().cloned()));
    }
    query
}

async fn rank_space(
    tx: &DatabaseTransaction,
    query: Select<change::Entity>,
    requested: Option<&HashMap<Uuid, Vec<Uuid>>>,
    since: Option<chrono::DateTime<chrono::Utc>>,
) -> Result<Vec<FeedKey>, DbErr> {
    let mut newest = HashMap::new();
    let mut after = None::<(DateTimeWithTimeZone, Uuid)>;
    let mut query = query
        .select_only()
        .columns([C::EventTime, C::ChangeId])
        .expr_as(resolved_card(), "resolved_id")
        .order_by_desc(C::EventTime)
        .order_by_desc(C::ChangeId)
        .limit(BATCH);
    if let Some(since) = since {
        query = query.filter(C::EventTime.gte(since.fixed_offset()));
    }
    if let Some(requested) = requested {
        query = query.filter(resolved_card().is_in(requested.keys().copied()));
    }
    loop {
        let mut part = query.clone();
        if let Some((at, id)) = after {
            part = part.filter(
                Expr::tuple([
                    Expr::col((change::Entity, C::EventTime)),
                    Expr::col((change::Entity, C::ChangeId)),
                ])
                .lt(Expr::tuple([Expr::val(at), Expr::val(id)])),
            );
        }
        let rows = part
            .into_tuple::<(DateTimeWithTimeZone, Uuid, Uuid)>()
            .all(tx)
            .await?;
        for (at, _, id) in &rows {
            newest.entry(*id).or_insert(at.timestamp_millis());
        }
        if rows.len() < BATCH as usize {
            break;
        }
        after = rows.last().map(|(at, change, _)| (*at, *change));
    }
    Ok(newest.into_iter().map(|(id, at)| (at, id)).collect())
}
