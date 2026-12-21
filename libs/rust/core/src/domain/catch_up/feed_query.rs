use std::cmp::{Reverse, max};
use std::collections::{BinaryHeap, HashMap};
use std::slice::from_ref;
use std::vec::IntoIter;

use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Cond, Expr, ExprTrait, Func, JoinType};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait, Select,
};
use uuid::Uuid;

use super::feed::{FeedError, FeedFilters, FeedIdentity, FeedKey};
use super::feed_render::Records;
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
        let target = CallTarget::Space(&slug);
        if !read_operation_allowed(tx, state, caller, target, "get_space").await? {
            if explicit {
                return Err(FeedError::NotFound);
            }
            continue;
        }
        if explicit || read_operation_allowed(tx, state, caller, target, "list_feed").await? {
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

pub(super) struct FeedAccess<'a> {
    pub tx: &'a DatabaseTransaction,
    pub state: &'a LibraryState,
    pub caller: &'a Caller,
    pub tenant: Uuid,
}

impl Selection {
    pub async fn read(
        access: &FeedAccess<'_>,
        spaces: &[FeedSpace],
        filters: &FeedFilters,
        boundary: Option<FeedKey>,
        limit: usize,
    ) -> Result<Self, FeedError> {
        let mut selection = Self {
            total: 0,
            requested: requested_cards(access.tx, access.tenant, filters).await?,
            heap: BinaryHeap::new(),
            spaces: Vec::new(),
        };
        for space in spaces {
            let (total, keys) = rank_space(
                access,
                space,
                filters,
                selection.requested.as_ref(),
                (boundary, limit),
            )
            .await?;
            selection.total += total;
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

pub(super) fn live_cards(tenant: Uuid) -> Select<card::Entity> {
    card::Entity::find()
        .filter(D::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(D::TenantId.eq(tenant))
        .filter(D::MergedInto.is_null())
}

fn resolved_card() -> Expr {
    Expr::expr(Func::coalesce([
        Expr::col((card::Entity, D::MergedInto)),
        Expr::col((change::Entity, C::CardId)),
    ]))
}

pub(super) fn card_changes(
    tenant: Uuid,
    ids: &[Uuid],
    filters: &FeedFilters,
) -> Select<change::Entity> {
    let aliases = card::Entity::find()
        .select_only()
        .column(D::Id)
        .filter(D::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(D::TenantId.eq(tenant))
        .filter(D::MergedInto.is_in(ids.iter().copied()))
        .into_query();
    let mut query = change::Entity::find()
        .join(
            JoinType::InnerJoin,
            change::Entity::belongs_to(card::Entity)
                .from((C::InstanceNumber, C::CardId))
                .to((D::InstanceNumber, D::Id))
                .into(),
        )
        .filter(C::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(C::TenantId.eq(tenant))
        .filter(
            Cond::any()
                .add(C::CardId.is_in(ids.iter().copied()))
                .add(C::CardId.in_subquery(aliases)),
        )
        .expr_as(resolved_card(), "resolved_id");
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

#[derive(Clone, sea_orm::FromQueryResult)]
pub(super) struct ChangeRef {
    pub space_id: Uuid,
    pub record_kind: String,
    pub record_id: Uuid,
    pub version_id: Option<Uuid>,
    pub outermost_id: Option<Uuid>,
}

#[derive(sea_orm::FromQueryResult)]
struct LatestChange {
    resolved_id: Uuid,
    newest: DateTimeWithTimeZone,
    #[sea_orm(nested)]
    record: ChangeRef,
}

async fn rank_space(
    access: &FeedAccess<'_>,
    space: &FeedSpace,
    filters: &FeedFilters,
    requested: Option<&HashMap<Uuid, Vec<Uuid>>>,
    (boundary, limit): (Option<FeedKey>, usize),
) -> Result<(usize, Vec<FeedKey>), FeedError> {
    let mut cards = live_cards(access.tenant).filter(D::SpaceId.eq(space.identity.id));
    if let Some(ids) = requested {
        cards = cards.filter(D::Id.is_in(ids.keys().copied()));
    }
    if let Some(since) = filters.since {
        cards = cards.filter(D::LastAt.gte(since.fixed_offset()));
    }
    let mut best = BinaryHeap::new();
    let mut total = 0;
    let mut after = None;
    loop {
        let part = seek_cards(cards.clone(), after, access.tx).await?;
        let ids = part.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        let ranked = rank_cards(access, space, &ids, filters).await?;
        total += ranked.len();
        for key in ranked
            .into_iter()
            .filter(|key| boundary.is_none_or(|bound| *key < bound))
        {
            best.push(Reverse(key));
            if best.len() > limit {
                best.pop();
            }
        }
        if part.len() < BATCH as usize {
            break;
        }
        after = part.last().copied();
    }
    Ok((
        total,
        best.into_sorted_vec()
            .into_iter()
            .map(|Reverse(key)| key)
            .collect(),
    ))
}

async fn seek_cards(
    mut cards: Select<card::Entity>,
    after: Option<(Uuid, DateTimeWithTimeZone)>,
    tx: &DatabaseTransaction,
) -> Result<Vec<(Uuid, DateTimeWithTimeZone)>, DbErr> {
    if let Some((id, at)) = after {
        cards = cards.filter(
            Expr::tuple([Expr::col(D::LastAt), Expr::col(D::Id)])
                .lt(Expr::tuple([Expr::val(at), Expr::val(id)])),
        );
    }
    cards
        .select_only()
        .columns([D::Id, D::LastAt])
        .order_by_desc(D::LastAt)
        .order_by_desc(D::Id)
        .limit(BATCH)
        .into_tuple()
        .all(tx)
        .await
}

async fn rank_cards(
    access: &FeedAccess<'_>,
    space: &FeedSpace,
    ids: &[Uuid],
    filters: &FeedFilters,
) -> Result<Vec<FeedKey>, FeedError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    // One newest time per record and version suffices to decide a card's eligibility.
    let mut query = card_changes(access.tenant, ids, filters)
        .select_only()
        .expr_as(resolved_card(), "resolved_id")
        .expr_as(
            Func::max(Expr::col((change::Entity, C::EventTime))),
            "newest",
        )
        .columns([
            C::SpaceId,
            C::RecordKind,
            C::RecordId,
            C::VersionId,
            C::OutermostId,
        ])
        .group_by(resolved_card());
    for column in [
        C::SpaceId,
        C::RecordKind,
        C::RecordId,
        C::VersionId,
        C::OutermostId,
    ] {
        query = query.group_by(column);
    }
    if let Some(since) = filters.since {
        query = query.filter(C::EventTime.gte(since.fixed_offset()));
    }
    let candidates = query.into_model::<LatestChange>().all(access.tx).await?;
    let records = Records::load(
        access,
        from_ref(space),
        candidates.iter().map(|row| &row.record),
        [],
    )
    .await?;
    let mut newest = HashMap::new();
    for row in candidates
        .into_iter()
        .filter(|row| records.readable(&row.record))
    {
        let at = row.newest.timestamp_millis();
        let latest = newest.entry(row.resolved_id).or_insert(at);
        *latest = max(at, *latest);
    }
    Ok(newest.into_iter().map(|(id, at)| (at, id)).collect())
}
