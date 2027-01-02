use std::cmp::{Reverse, max};
use std::collections::{BTreeSet, BinaryHeap, HashMap, HashSet};
use std::iter::once;
use std::slice::from_ref;
use std::sync::Arc;
use std::vec::IntoIter;

use chrono::{DateTime, Utc};
use lorebay_storage::{ScopeKind, non_removal_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{
    Cond, Expr, ExprTrait, Func, JoinType, Order, Query, SelectStatement, SimpleExpr,
};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait, Select,
};
use uuid::Uuid;

use super::feed::{
    FeedError, FeedFilters, FeedIdentity, FeedKey, FeedPageRequest, LIST_FEED, check_people_filters,
};
use super::grouping::LIVE_INSTANCE;
use super::mutes::ActiveMutes;
use super::seen_reads::{OPERATION, Reader, Scan};
use crate::domain::space_access::{
    SpaceAccessError, check_caller_namespace, role_in_space, tenant_space,
};
use crate::domain::stored::require_stored_id;
use crate::entity::{
    change_card as card, indexed_change as change, member, seen_change as seen, space,
    space_goal as goal, space_goal_check as check, space_knowledge as knowledge,
    space_knowledge_version as version, space_person as person, space_person_request as request,
    space_task as task, space_task_result as result,
};
use crate::repository::{agent_active_spaces, current_identity_query, reader_spaces_within};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, LibraryState, NamespaceIdentity,
    OperationHandle, TargetKind, decode_task_id, encode_task_id,
};

// Bounds query bind parameters and exclusion predicates independently of feed batch size.
pub(super) const QUERY_PART: u64 = 128;
use card::Column as D;
use change::Column as C;

#[derive(Clone)]
pub(super) struct FeedSpace {
    pub identity: FeedIdentity,
    pub token: String,
    pub members: bool,
    pub history: bool,
    pub requests: bool,
    pub joined_at: Option<DateTimeWithTimeZone>,
    pub goal: Option<Uuid>,
    pub mutes: Option<Arc<ActiveMutes>>,
}

pub(super) async fn check_feed_policy(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    target: CallTarget<'_>,
    operation: &'static str,
) -> Result<(), FeedError> {
    let call = CallContext::builder()
        .caller(caller)
        .operation(CallOperation::Read(operation))
        .target(target)
        .build();
    state.allow_call(tx, &call).await??;
    Ok(())
}

pub(super) async fn feed_access<'a>(
    handle: OperationHandle<'a>,
    state: &'a LibraryState,
    caller: &'a Caller,
    namespace: &str,
    (reference, operation): (Option<&str>, &'static str),
) -> Result<(FeedAccess<'a>, NamespaceIdentity), FeedError> {
    let tx = handle.transaction();
    let target = reference.map_or(CallTarget::None, CallTarget::Space);
    check_feed_policy(tx, state, caller, target, operation).await?;
    let namespace = check_caller_namespace(tx, caller, namespace).await?;
    let tenant = require_stored_id(&namespace.id)?;
    Ok((
        FeedAccess {
            tx,
            state,
            caller,
            tenant,
            shared_channel: false,
        },
        NamespaceIdentity::new(caller.tenant_kind, namespace),
    ))
}

pub(super) type SpaceCandidate = (Uuid, String, String, String, Option<DateTimeWithTimeZone>);

impl FeedAccess<'_> {
    pub async fn spaces(
        &self,
        filters: &FeedFilters,
        operation: &'static str,
        ids: Option<&HashSet<Uuid>>,
    ) -> Result<Vec<FeedSpace>, FeedError> {
        let condition = Cond::all().add(self.space_selection(filters, operation, ids).await?);
        let rows = self.space_candidates(operation, condition, None).await?;
        if filters.space.is_some() {
            self.require_space_roles(&rows).await?;
        }
        let mut spaces = Vec::new();
        for mut space in self
            .readable_spaces(rows, filters, operation)
            .await?
            .into_iter()
            .flatten()
        {
            if let Some(reference) = filters.goal.as_deref() {
                space.goal = Some(
                    self.live_goal(
                        OperationHandle::Read(self.tx, &self.state.settings().catalogs),
                        space.identity.id,
                        reference,
                    )
                    .await?,
                );
            }
            spaces.push(space);
        }
        if (filters.space.is_some() && spaces.is_empty())
            || ids.is_some_and(|ids| ids.len() != spaces.len())
        {
            return Err(FeedError::NotFound);
        }
        check_people_filters(self.tx, self.tenant, &spaces, filters).await?;
        Ok(spaces)
    }

    async fn space_selection(
        &self,
        filters: &FeedFilters,
        operation: &'static str,
        ids: Option<&HashSet<Uuid>>,
    ) -> Result<Expr, FeedError> {
        if let Some(reference) = filters.space.as_deref() {
            return Ok(space::Column::Id.eq(self.space_id(reference).await?));
        }
        let mut membership = self.membership_filter()?;
        if let Some(ids) = ids {
            return Ok(Self::member_page(
                &membership,
                &ids.iter().copied().collect::<Vec<_>>(),
                None,
            ));
        }
        if operation == OPERATION
            && let Some(cards) = &filters.cards
        {
            let card_spaces = requested_card_query(self.tenant, cards)
                .column(D::SpaceId)
                .into_query();
            membership.and_where(member::Column::SpaceId.in_subquery(card_spaces));
        }
        Ok(space::Column::Id.in_subquery(membership))
    }

    async fn require_space_roles(&self, rows: &[SpaceCandidate]) -> Result<(), FeedError> {
        for row in rows {
            if role_in_space(
                OperationHandle::Read(self.tx, &self.state.settings().catalogs),
                self.caller,
                &row.0.to_string(),
            )
            .await?
            .is_none()
            {
                return Err(FeedError::NotFound);
            }
        }
        Ok(())
    }

    pub async fn space_id(&self, reference: &str) -> Result<Uuid, FeedError> {
        if reference.contains('\0') {
            return Err(FeedError::NotFound);
        }
        match tenant_space(self.tx, self.caller, reference).await {
            Ok((space, _)) => Ok(space.id),
            Err(SpaceAccessError::NotFound) => Err(FeedError::NotFound),
            Err(error) => Err(error.into()),
        }
    }

    pub fn membership_filter(&self) -> Result<SelectStatement, FeedError> {
        let reader = require_stored_id(self.caller.person_id())?;
        let mut memberships = reader_spaces_within(reader, self.caller.token_space());
        memberships.and_where(member::Column::TenantId.eq(self.tenant));
        if self.caller.is_agent() {
            let agent = require_stored_id(self.caller.agent()?)?;
            memberships.and_where(member::Column::SpaceId.in_subquery(agent_active_spaces(
                self.tenant,
                reader,
                agent,
            )));
        }
        Ok(memberships)
    }

    pub(super) fn member_page(base: &SelectStatement, ids: &[Uuid], before: Option<Uuid>) -> Expr {
        let mut membership = base.clone();
        match ids {
            [] => {}
            [id] => {
                membership.and_where(member::Column::SpaceId.eq(*id));
            }
            _ => {
                membership.and_where(member::Column::SpaceId.is_in(ids.iter().copied()));
            }
        }
        if let Some(id) = before {
            membership.and_where(member::Column::SpaceId.lt(id));
        }
        space::Column::Id.in_subquery(membership)
    }

    pub async fn space_candidates(
        &self,
        operation: &str,
        condition: Cond,
        limit: Option<u64>,
    ) -> Result<Vec<SpaceCandidate>, DbErr> {
        let reader = require_stored_id(self.caller.person_id())?;
        current_identity_query()
            .column(space::Column::LinkToken)
            .filter(space::Column::TenantId.eq(self.tenant))
            .filter(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Tenant,
                Expr::val(self.tenant),
            )))
            .filter(Expr::not_exists(non_removal_tombstones(
                ScopeKind::Space,
                col(space::Column::Id),
            )))
            .filter(condition)
            .expr_as(
                membership_join_time(reader, self.tenant, operation, self.caller.token_space()),
                "joined_at",
            )
            .order_by_desc(space::Column::Id)
            .limit(limit)
            .into_tuple()
            .all(self.tx)
            .await
    }

    pub async fn readable_space(
        &self,
        row: SpaceCandidate,
        filters: &FeedFilters,
        operation: &'static str,
    ) -> Result<Option<FeedSpace>, FeedError> {
        Ok(self
            .readable_spaces(vec![row], filters, operation)
            .await?
            .into_iter()
            .next()
            .flatten())
    }

    pub async fn readable_spaces(
        &self,
        rows: Vec<SpaceCandidate>,
        filters: &FeedFilters,
        operation: &'static str,
    ) -> Result<Vec<Option<FeedSpace>>, FeedError> {
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        let includes = |kind: &str| filters.kinds.is_empty() || filters.kinds.contains(kind);
        let operations = [
            Some("get_space"),
            filters.space.is_none().then_some(operation),
            includes("people_and_live_views").then_some("list_members"),
            (includes("knowledge") || includes("answers")).then_some("get_knowledge_history"),
        ];
        let space_ids = rows
            .iter()
            .map(|(id, ..)| id.to_string())
            .collect::<Vec<_>>();
        let calls = space_ids
            .iter()
            .flat_map(|space_id| {
                let target = CallTarget::Space(space_id);
                operations.into_iter().flatten().map(move |op| {
                    CallContext::builder()
                        .caller(self.caller)
                        .operation(CallOperation::Read(op))
                        .target(target)
                        .build()
                })
            })
            .collect::<Vec<_>>();
        let mut decisions = self
            .state
            .allow_caller_policy_batch(self.tx, &calls)
            .await?
            .into_iter();
        Ok(rows
            .into_iter()
            .map(|(id, name, slug, token, joined_at)| {
                let [visible, read, members, history] = operations
                    .map(|op| op.map(|_| matches!(decisions.next(), Some(Allowance::Allowed))));
                (visible == Some(true) && read != Some(false)).then_some(FeedSpace {
                    identity: FeedIdentity { id, slug, name },
                    token,
                    members: members == Some(true),
                    history: history == Some(true),
                    requests: !self.shared_channel,
                    joined_at,
                    goal: None,
                    mutes: None,
                })
            })
            .collect())
    }
}

fn membership_join_time(
    reader: Uuid,
    tenant: Uuid,
    operation: &str,
    token_space: Option<Uuid>,
) -> Expr {
    if operation == LIST_FEED {
        return Expr::val(Option::<DateTimeWithTimeZone>::None);
    }
    let membership = reader_spaces_within(reader, token_space)
        .clear_selects()
        .column(member::Column::CreatedAt)
        .and_where(col(member::Column::SpaceId).eq(col(space::Column::Id)))
        .and_where(member::Column::TenantId.eq(tenant))
        .to_owned();
    Expr::SubQuery(None, Box::new(membership.into()))
}

pub(super) struct Selection {
    pub total: usize,
    pub requested: Option<HashMap<Uuid, RequestedCard>>,
    keys: IntoIter<FeedKey>,
}

#[derive(Clone, Copy)]
pub(super) struct FeedAccess<'a> {
    pub tx: &'a DatabaseTransaction,
    pub state: &'a LibraryState,
    pub caller: &'a Caller,
    pub tenant: Uuid,
    pub shared_channel: bool,
}

impl Selection {
    pub async fn read(
        access: &FeedAccess<'_>,
        spaces: &[FeedSpace],
        filters: &FeedFilters,
        page: &FeedPageRequest,
    ) -> Result<Self, FeedError> {
        let requested = requested_cards(access.tx, access.tenant, filters).await?;
        let (total, keys) = if spaces.is_empty() {
            (0, Vec::new())
        } else {
            rank_spaces(
                access,
                spaces,
                filters,
                requested.as_ref(),
                (page.boundary, page.limit + 1, page.total.is_some()),
            )
            .await?
        };
        Ok(Self {
            total,
            requested,
            keys: keys.into_iter(),
        })
    }
}

impl Iterator for Selection {
    type Item = FeedKey;

    fn next(&mut self) -> Option<FeedKey> {
        self.keys.next()
    }
}

pub(super) struct RequestedCard {
    pub space: Uuid,
    pub aliases: Vec<Uuid>,
}

pub(super) async fn requested_cards(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    filters: &FeedFilters,
) -> Result<Option<HashMap<Uuid, RequestedCard>>, DbErr> {
    let Some(ids) = filters.cards.as_ref() else {
        return Ok(None);
    };
    let mut requested = HashMap::new();
    for (id, merged, space) in requested_card_query(tenant, ids)
        .columns([D::Id, D::MergedInto, D::SpaceId])
        .order_by_asc(D::Id)
        .into_tuple::<(Uuid, Option<Uuid>, Uuid)>()
        .all(tx)
        .await?
    {
        requested
            .entry(merged.unwrap_or(id))
            .or_insert_with(|| RequestedCard {
                space,
                aliases: Vec::new(),
            })
            .aliases
            .push(id);
    }
    Ok(Some(requested))
}

fn requested_card_query(tenant: Uuid, ids: &BTreeSet<Uuid>) -> Select<card::Entity> {
    card::Entity::find()
        .select_only()
        .filter(D::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(D::TenantId.eq(tenant))
        .filter(D::Id.is_in(ids.iter().copied()))
}

pub(super) fn live_cards(tenant: Uuid) -> Select<card::Entity> {
    card::Entity::find()
        .filter(D::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(D::TenantId.eq(tenant))
        .filter(D::MergedInto.is_null())
}

pub(super) fn resolved_card() -> Expr {
    Expr::expr(Func::coalesce([
        Expr::col((card::Entity, D::MergedInto)),
        Expr::col((change::Entity, C::CardId)),
    ]))
}

pub(super) fn card_matches(tenant: Uuid, space: Uuid, id: Uuid) -> Expr {
    let requested = card::Entity::find_by_id((LIVE_INSTANCE, id))
        .select_only()
        .expr_as(Func::coalesce([col(D::MergedInto), col(D::Id)]), "resolved")
        .filter(D::TenantId.eq(tenant))
        .filter(D::SpaceId.eq(space))
        .into_query();
    resolved_card().in_subquery(requested)
}

fn card_changes(
    tenant: Uuid,
    ids: Option<&[Uuid]>,
    filters: &FeedFilters,
) -> Select<change::Entity> {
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
        .expr_as(resolved_card(), "resolved_id");
    if let Some(ids) = ids {
        let aliases = card::Entity::find()
            .select_only()
            .column(D::Id)
            .filter(D::InstanceNumber.eq(LIVE_INSTANCE))
            .filter(D::TenantId.eq(tenant))
            .filter(D::MergedInto.is_in(ids.iter().copied()))
            .into_query();
        query = query.filter(
            Cond::any()
                .add(C::CardId.is_in(ids.iter().copied()))
                .add(C::CardId.in_subquery(aliases)),
        );
    }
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
    if let Some((start, end)) = filters.within {
        query = query
            .filter(C::EventTime.gte(start.fixed_offset()))
            .filter(C::EventTime.lt(end.fixed_offset()));
    }
    query
}

pub(super) fn space_in<Col: ColumnTrait>(column: Col, spaces: &[FeedSpace]) -> SimpleExpr {
    match spaces {
        [space] => column.eq(space.identity.id),
        _ => column.is_in(spaces.iter().map(|space| space.identity.id)),
    }
}

pub(super) fn matching_spaces(
    spaces: &[FeedSpace],
    ids: impl IntoIterator<Item = Uuid>,
) -> Vec<FeedSpace> {
    let ids = ids.into_iter().collect::<HashSet<_>>();
    spaces
        .iter()
        .filter(|space| ids.contains(&space.identity.id))
        .cloned()
        .collect()
}

async fn rank_spaces(
    access: &FeedAccess<'_>,
    spaces: &[FeedSpace],
    filters: &FeedFilters,
    requested: Option<&HashMap<Uuid, RequestedCard>>,
    (boundary, limit, skip_total): (Option<FeedKey>, usize, bool),
) -> Result<(usize, Vec<FeedKey>), FeedError> {
    let cards = filtered_cards(access.tenant, spaces, filters, requested);
    let mut best = BinaryHeap::new();
    let mut total = 0;
    let mut after = None;
    loop {
        let part = seek_cards(
            cards.clone(),
            after,
            access.tx,
            access.state.settings().core.feed_batch,
        )
        .await?;
        let ids = part.iter().map(|(id, _, _)| *id).collect::<Vec<_>>();
        let batch_spaces = matching_spaces(spaces, part.iter().map(|(_, space, _)| *space));
        let ranked = rank_cards(access, &batch_spaces, &ids, filters).await?;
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
        if part.len() < access.state.settings().core.feed_batch as usize {
            break;
        }
        // Seek starts at the newest card because hidden changes can sit above the cursor boundary.
        if skip_total
            && best.len() == limit
            && let Some((Reverse((min_ms, _)), (_, _, last_at))) = best.peek().zip(part.last())
            && *min_ms > last_at.timestamp_millis()
        {
            break;
        }
        after = part.last().map(|&(id, _, last_at)| (id, last_at));
    }
    Ok((
        total,
        best.into_sorted_vec()
            .into_iter()
            .map(|Reverse(key)| key)
            .collect(),
    ))
}

fn filtered_cards(
    tenant: Uuid,
    spaces: &[FeedSpace],
    filters: &FeedFilters,
    requested: Option<&HashMap<Uuid, RequestedCard>>,
) -> Select<card::Entity> {
    let mut cards = live_cards(tenant).filter(space_in(D::SpaceId, spaces));
    if let [space] = spaces
        && let Some(goal) = space.goal
    {
        cards = cards.filter(
            Cond::any()
                .add(
                    Cond::all()
                        .add(D::AnchorKind.eq("goal"))
                        .add(D::AnchorId.eq(goal)),
                )
                .add(D::AnchorKind.eq("space")),
        );
    }
    if let Some(ids) = requested {
        cards = cards.filter(D::Id.is_in(ids.keys().copied()));
    }
    if let Some(since) = filters.since {
        cards = cards.filter(D::LastAt.gte(since.fixed_offset()));
    }
    if let Some((start, end)) = filters.within {
        cards = cards
            .filter(D::LastAt.gte(start.fixed_offset()))
            .filter(D::FirstAt.lt(end.fixed_offset()));
    }
    cards
}

async fn seek_cards(
    mut cards: Select<card::Entity>,
    after: Option<(Uuid, DateTimeWithTimeZone)>,
    tx: &DatabaseTransaction,
    limit: u64,
) -> Result<Vec<(Uuid, Uuid, DateTimeWithTimeZone)>, DbErr> {
    if let Some((id, at)) = after {
        cards = cards.filter(
            Expr::tuple([Expr::col(D::LastAt), Expr::col(D::Id)])
                .lt(Expr::tuple([Expr::val(at), Expr::val(id)])),
        );
    }
    cards
        .select_only()
        .columns([D::Id, D::SpaceId, D::LastAt])
        .order_by_desc(D::LastAt)
        .order_by_desc(D::Id)
        .limit(limit)
        .into_tuple()
        .all(tx)
        .await
}

async fn rank_cards(
    access: &FeedAccess<'_>,
    spaces: &[FeedSpace],
    ids: &[Uuid],
    filters: &FeedFilters,
) -> Result<Vec<FeedKey>, FeedError> {
    if ids.is_empty() || spaces.is_empty() {
        return Ok(Vec::new());
    }
    let mut query = readable_changes(access.tenant, Some(ids), filters, spaces)
        .filter(space_in(C::SpaceId, spaces))
        .select_only()
        .expr_as(resolved_card(), "resolved_id")
        .expr_as(task_key(), "task_key")
        .expr_as(goal_key(), "goal_key")
        .expr_as(
            Func::max(Expr::col((change::Entity, C::EventTime))),
            "newest",
        )
        .columns([C::RecordKind, C::RecordId]);
    let key = [resolved_card(), col(C::RecordKind), col(C::RecordId)];
    for field in &key {
        query = query
            .group_by(field.clone())
            .order_by(field.clone(), Order::Asc);
    }
    query = query
        .group_by(task::Column::RandomId)
        .group_by(goal::Column::Id)
        .order_by(task_key(), Order::Asc)
        .order_by(goal_key(), Order::Asc);
    if let Some(since) = filters.since {
        query = query.filter(C::EventTime.gte(since.fixed_offset()));
    }
    let mut newest = HashMap::new();
    let mut after = None;
    loop {
        let mut batch = query.clone().limit(access.state.settings().core.feed_batch);
        if let Some(after) = after {
            let key = key.clone().into_iter().chain([task_key(), goal_key()]);
            batch = batch.filter(Expr::tuple(key).gt(Expr::tuple(after)));
        }
        let part = batch.into_model::<LatestChange>().all(access.tx).await?;
        let policy = allowed_records(access, part.iter().map(|row| &row.record)).await?;
        for row in part.iter().filter(|row| row.record.readable(&policy)) {
            let at = row.newest.timestamp_millis();
            let latest = newest.entry(row.resolved_id).or_insert(at);
            *latest = max(at, *latest);
        }
        let Some(last) = part
            .last()
            .filter(|_| part.len() == access.state.settings().core.feed_batch as usize)
        else {
            break;
        };
        after = Some([
            Expr::val(last.resolved_id),
            Expr::val(last.record.record_kind.clone()),
            Expr::val(last.record.record_id),
            Expr::val(last.record.task_key),
            Expr::val(last.record.goal_key),
        ]);
    }
    Ok(newest.into_iter().map(|(id, at)| (at, id)).collect())
}

pub(super) fn readable_changes(
    tenant: Uuid,
    ids: Option<&[Uuid]>,
    filters: &FeedFilters,
    spaces: &[FeedSpace],
) -> Select<change::Entity> {
    use task::Column as T;
    let query = card_changes(tenant, ids, filters)
        .join(
            JoinType::LeftJoin,
            change::Entity::belongs_to(task::Entity)
                .from((C::TenantId, C::SpaceId))
                .to((T::TenantId, T::SpaceId))
                .on_condition(|_, _| {
                    let target = Expr::case(C::RecordKind.eq("task"), col(C::RecordId))
                        .finally(col(C::OutermostId));
                    Cond::all().add(col(T::Id).eq(target))
                })
                .into(),
        )
        .join(
            JoinType::LeftJoin,
            change::Entity::belongs_to(goal::Entity)
                .from((C::TenantId, C::SpaceId))
                .to((goal::Column::TenantId, goal::Column::SpaceId))
                .on_condition(|_, _| {
                    let target = Expr::case(C::RecordKind.eq("goal"), col(C::RecordId))
                        .finally(col(C::OutermostId));
                    Cond::all().add(col(goal::Column::Id).eq(target))
                })
                .into(),
        )
        .expr_as(task_key(), "task_key")
        .expr_as(goal_key(), "goal_key");
    let selected = spaces
        .iter()
        .filter_map(|space| {
            space
                .goal
                .map(|goal| C::SpaceId.eq(space.identity.id).and(C::GoalId.eq(goal)))
        })
        .collect::<Vec<_>>();
    let query = if selected.is_empty() {
        query
    } else {
        query.filter(selected.into_iter().fold(Cond::any(), Cond::add))
    };
    let mut allowed = Cond::any()
        .add(task_change())
        .add(goal_change())
        .add(knowledge_change(spaces))
        .add(membership_change(spaces));
    if spaces.iter().all(|space| space.requests) {
        allowed = allowed.add(request_change());
    }
    let query = query.filter(allowed);
    if let Some(mutes) = spaces.first().and_then(|space| space.mutes.as_deref())
        && let Some(condition) = mutes_condition(mutes)
    {
        return query.filter(condition);
    }
    query
}

fn mutes_condition(mutes: &ActiveMutes) -> Option<Cond> {
    if mutes.agents.is_empty() && mutes.goals.is_empty() {
        return None;
    }
    let mut muted = Cond::any();
    if !mutes.agents.is_empty() {
        muted = muted.add(
            C::ActorAgentId
                .is_not_null()
                .and(C::ActorAgentId.is_in(mutes.agents.iter().copied())),
        );
    }
    if !mutes.goals.is_empty() {
        muted = muted.add(
            C::GoalId
                .is_not_null()
                .and(C::GoalId.is_in(mutes.goals.iter().copied())),
        );
    }
    Some(if mutes.waiting_requests.is_empty() {
        Cond::all().add(muted.not())
    } else {
        let waiting = Cond::all()
            .add(C::Kind.eq("answers"))
            .add(C::RequestId.is_not_null())
            .add(C::RequestId.is_in(mutes.waiting_requests.iter().copied()));
        Cond::any().add(muted.not()).add(waiting)
    })
}

impl Reader<'_> {
    pub(super) fn window_candidates(
        &self,
        space: &FeedSpace,
        cards: Option<&[Uuid]>,
        mode: Scan,
        extra: &Cond,
    ) -> Cond {
        let mut candidates = Cond::all();
        if matches!(mode, Scan::RecentCards)
            && cards.is_none()
            && extra.is_empty()
            && let Some(joined_at) = space.joined_at
        {
            let unseen_cards =
                readable_changes(self.access.tenant, None, self.filters, from_ref(space))
                    .filter(C::SpaceId.eq(space.identity.id))
                    .filter(C::EventTime.gte(self.caught_up_from()))
                    .filter(unseen(self.person, joined_at.with_timezone(&Utc)))
                    .select_only()
                    .expr_as(resolved_card(), "resolved_id")
                    .into_query();
            // A card with unseen changes still ranks by its latest readable activity.
            candidates = candidates.add(resolved_card().in_subquery(unseen_cards));
        }
        candidates
    }
}

pub(super) fn col(column: impl ColumnTrait) -> Expr {
    Expr::col(column.as_column_ref())
}

pub(super) fn task_key() -> Expr {
    Expr::expr(Func::coalesce([
        col(task::Column::RandomId),
        Expr::val(Uuid::nil()),
    ]))
}

pub(super) fn goal_key() -> Expr {
    Expr::expr(Func::coalesce([
        col(goal::Column::Id),
        Expr::val(Uuid::nil()),
    ]))
}

#[derive(Default)]
pub(super) struct ObjectIds {
    pub tasks: BTreeSet<Uuid>,
    pub other: BTreeSet<Uuid>,
}

impl ObjectIds {
    pub fn parse(ids: &[String], invalid: FeedError) -> Result<Self, FeedError> {
        let mut keys = Self::default();
        for id in ids {
            if let Ok(id) = Uuid::parse_str(id) {
                keys.other.insert(id);
            } else if let Some(id) = decode_task_id(id) {
                keys.tasks.insert(id);
            } else {
                return Err(invalid);
            }
        }
        Ok(keys)
    }

    pub fn condition(&self) -> Cond {
        Cond::any()
            .add(
                C::ObjectKind
                    .ne("task")
                    .and(C::ObjectId.is_in(self.other.iter().copied())),
            )
            .add(
                C::ObjectKind
                    .eq("task")
                    .and(task_key().is_in(self.tasks.iter().copied())),
            )
    }
}

pub(super) fn unseen(person: Uuid, joined_at: DateTime<Utc>) -> Cond {
    let attribution = person_actor(col(C::ActorKind), col(C::ActorPersonId));
    Cond::all()
        .add(C::EventTime.gt(joined_at.fixed_offset()))
        .add(
            Cond::any()
                .add(attribution.not())
                .add(C::ActorPersonId.ne(person)),
        )
        .add(not_seen(person))
}

pub(super) fn not_seen(person: Uuid) -> Expr {
    use seen::Column as S;
    Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(seen::Entity)
            .and_where(col(S::TenantId).eq(col(C::TenantId)))
            .and_where(S::PersonId.eq(person))
            .and_where(col(S::ChangeId).eq(col(C::ChangeId)))
            .to_owned(),
    )
    .not()
}

// Agents carry their sponsor's ID, but only a person's own changes count as their own.
pub(crate) fn person_actor(kind: Expr, person: Expr) -> Cond {
    Cond::all()
        .add(kind.clone().is_not_null())
        .add(kind.eq(Expr::Constant("person".into())))
        .add(person.is_not_null())
}

pub(super) async fn has_peer_change(
    access: &FeedAccess<'_>,
    space: &FeedSpace,
    filters: &FeedFilters,
    (person, joined_at): (Uuid, DateTimeWithTimeZone),
) -> Result<bool, FeedError> {
    let attribution = person_actor(col(C::ActorKind), col(C::ActorPersonId));
    let actor = C::ActorPersonId;
    let keys = change::Entity::find()
        .filter(C::InstanceNumber.eq(LIVE_INSTANCE))
        .filter(C::TenantId.eq(access.tenant))
        .filter(C::SpaceId.eq(space.identity.id));
    let visible = readable_changes(access.tenant, None, filters, from_ref(space))
        .filter(C::SpaceId.eq(space.identity.id))
        .filter(C::EventTime.gt(joined_at));
    let people = keys.clone().filter(attribution.clone());
    let visible_people = visible.clone().filter(attribution.clone());
    for range in [actor.lt(person), actor.gt(person)] {
        let actors = people
            .clone()
            .filter(range)
            .select_only()
            .column(actor)
            .order_by_asc(actor);
        let mut next = actors.clone();
        while let Some(id) = next.into_tuple::<Uuid>().one(access.tx).await? {
            if actor_has_change(
                access,
                people.clone().filter(actor.eq(id)),
                visible_people.clone().filter(actor.eq(id)),
            )
            .await?
            {
                return Ok(true);
            }
            next = actors.clone().filter(actor.gt(id));
        }
    }
    let non_person = attribution.not();
    actor_has_change(
        access,
        keys.filter(non_person.clone()),
        visible.filter(non_person),
    )
    .await
}

async fn actor_has_change(
    access: &FeedAccess<'_>,
    keys: Select<change::Entity>,
    visible: Select<change::Entity>,
) -> Result<bool, FeedError> {
    let keys = keys
        .select_only()
        .columns([C::RecordKind, C::RecordId])
        .order_by_asc(C::RecordKind)
        .order_by_asc(C::RecordId);
    let mut next = keys.clone();
    // Seeking by record lets a refusal bypass all of that record's changes.
    while let Some((kind, id)) = next.into_tuple::<(String, Uuid)>().one(access.tx).await? {
        let record = visible
            .clone()
            .filter(C::RecordKind.eq(&kind))
            .filter(C::RecordId.eq(id))
            .select_only()
            .columns([C::RecordKind, C::RecordId])
            .expr_as(task_key(), "task_key")
            .expr_as(goal_key(), "goal_key")
            .into_model::<ChangeAccess>()
            .one(access.tx)
            .await?;
        if let Some(record) = record {
            let allowed = allowed_records(access, once(&record)).await?;
            if record.readable(&allowed) {
                return Ok(true);
            }
        }
        let key = Expr::tuple([col(C::RecordKind), col(C::RecordId)]);
        next = keys
            .clone()
            .filter(key.gt(Expr::tuple([Expr::val(kind), Expr::val(id)])));
    }
    Ok(false)
}

pub(super) async fn first_permitted_change(
    access: &FeedAccess<'_>,
    query: Select<change::Entity>,
    order: Order,
) -> Result<Option<(DateTime<Utc>, Uuid)>, FeedError> {
    let ascending = matches!(order, Order::Asc);
    let query = query
        .select_only()
        .columns([C::EventTime, C::ChangeId, C::RecordKind, C::RecordId])
        .expr_as(task_key(), "task_key")
        .expr_as(goal_key(), "goal_key")
        .order_by(C::EventTime, order.clone())
        .order_by(C::ChangeId, order);
    let mut after = Cond::all();
    let mut excluded = Cond::all();
    while let Some(row) = query
        .clone()
        .filter(after.clone())
        .filter(excluded.clone())
        .into_model::<ChangeEndpoint>()
        .one(access.tx)
        .await?
    {
        let allowed = allowed_records(access, once(&row.record)).await?;
        if row.record.readable(&allowed) {
            return Ok(Some((row.event_time.with_timezone(&Utc), row.change_id)));
        }
        for refused in row
            .record
            .targets()
            .filter(|target| !allowed.contains(target))
        {
            excluded = excluded.add(refused.excluded());
        }
        // A long card can contain more refused targets than fit in one query.
        if excluded.len() >= QUERY_PART as usize {
            let key = Expr::tuple([col(C::EventTime), col(C::ChangeId)]);
            let bound = Expr::tuple([Expr::val(row.event_time), Expr::val(row.change_id)]);
            after = Cond::all().add(if ascending {
                key.gt(bound)
            } else {
                key.lt(bound)
            });
            excluded = Cond::all();
        }
    }
    Ok(None)
}

fn task_change() -> Cond {
    use result::Column as R;
    Cond::all()
        .add(C::RecordKind.eq("task"))
        .add(task::Column::Id.is_not_null())
        .add(
            C::VersionId.is_null().or(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(result::Entity)
                    .and_where(col(R::Id).eq(col(C::VersionId)))
                    .and_where(col(R::TaskId).eq(col(C::RecordId)))
                    .to_owned(),
            )),
        )
}

fn goal_change() -> Cond {
    use check::Column as K;
    Cond::all().add(goal::Column::Id.is_not_null()).add(
        Cond::any().add(C::RecordKind.eq("goal")).add(
            C::RecordKind.eq("check").and(Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(check::Entity)
                    .and_where(col(K::Id).eq(col(C::RecordId)))
                    .and_where(col(K::GoalId).eq(col(goal::Column::Id)))
                    .and_where(col(K::TenantId).eq(col(C::TenantId)))
                    .to_owned(),
            )),
        ),
    )
}

fn request_change() -> Cond {
    use request::Column as R;
    Cond::all()
        .add(C::RecordKind.eq("request"))
        .add(
            C::OutermostId
                .is_null()
                .or(task::Column::Id.is_not_null())
                .or(goal::Column::Id.is_not_null()),
        )
        .add(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(request::Entity)
                .and_where(col(R::Id).eq(col(C::RecordId)))
                .and_where(col(R::SpaceId).eq(col(C::SpaceId)))
                .and_where(col(R::TenantId).eq(col(C::TenantId)))
                .to_owned(),
        ))
}

fn knowledge_change(spaces: &[FeedSpace]) -> Cond {
    use knowledge::Column as K;
    use version::Column as V;
    Cond::all()
        .add(C::RecordKind.eq("knowledge"))
        .add(Expr::exists(
            Query::select()
                .expr(Expr::val(1))
                .from(version::Entity)
                .inner_join(knowledge::Entity, col(K::Id).eq(col(V::KnowledgeId)))
                .and_where(col(V::Id).eq(col(C::VersionId)))
                .and_where(col(K::Id).eq(col(C::RecordId)))
                .and_where(col(K::SpaceId).eq(col(C::SpaceId)))
                .and_where(col(K::TenantId).eq(col(C::TenantId)))
                .and_where(
                    col(K::LatestVersion)
                        .eq(col(V::Version))
                        .or(C::SpaceId.is_in(
                            spaces
                                .iter()
                                .filter(|space| space.history)
                                .map(|space| space.identity.id),
                        )),
                )
                .to_owned(),
        ))
}

fn membership_change(spaces: &[FeedSpace]) -> Cond {
    use member::Column as M;
    use person::Column as P;
    let agent = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(member::Entity)
            .and_where(col(M::AgentId).eq(col(C::RecordId)))
            .and_where(col(M::SpaceId).eq(col(C::SpaceId)))
            .and_where(col(M::TenantId).eq(col(C::TenantId)))
            .and_where(M::AgentName.is_not_null())
            .to_owned(),
    );
    let person = Expr::exists(
        Query::select()
            .expr(Expr::val(1))
            .from(person::Entity)
            .and_where(col(P::Id).eq(col(C::RecordId)))
            .and_where(col(P::TenantId).eq(col(C::TenantId)))
            .to_owned(),
    );
    Cond::all()
        .add(
            C::SpaceId.is_in(
                spaces
                    .iter()
                    .filter(|space| space.members)
                    .map(|space| space.identity.id),
            ),
        )
        .add(
            C::RecordKind
                .eq("agent")
                .and(agent)
                .or(C::RecordKind.eq("person").and(person)),
        )
}

#[derive(sea_orm::FromQueryResult)]
struct LatestChange {
    resolved_id: Uuid,
    newest: DateTimeWithTimeZone,
    #[sea_orm(nested)]
    record: ChangeAccess,
}

#[derive(sea_orm::FromQueryResult)]
struct ChangeEndpoint {
    event_time: DateTimeWithTimeZone,
    change_id: Uuid,
    #[sea_orm(nested)]
    record: ChangeAccess,
}

#[derive(sea_orm::FromQueryResult)]
pub(super) struct ChangeAccess {
    record_kind: String,
    pub record_id: Uuid,
    task_key: Uuid,
    goal_key: Uuid,
}

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub(super) enum RecordRead {
    Goal(Uuid),
    Knowledge(Uuid),
    Request(Uuid),
    Task(Uuid),
}

impl RecordRead {
    fn excluded(self) -> Expr {
        let (kind, id) = match self {
            Self::Goal(id) => return goal_key().ne(id),
            Self::Knowledge(id) => ("knowledge", id),
            Self::Request(id) => ("request", id),
            Self::Task(id) => return task_key().ne(id),
        };
        C::RecordKind.ne(kind).or(C::RecordId.ne(id))
    }
}

impl ChangeAccess {
    fn targets(&self) -> impl Iterator<Item = RecordRead> {
        let record = match self.record_kind.as_str() {
            "knowledge" => Some(RecordRead::Knowledge(self.record_id)),
            "request" => Some(RecordRead::Request(self.record_id)),
            _ => None,
        };
        record
            .into_iter()
            .chain((!self.task_key.is_nil()).then_some(RecordRead::Task(self.task_key)))
            .chain((!self.goal_key.is_nil()).then_some(RecordRead::Goal(self.goal_key)))
    }

    pub fn readable(&self, allowed: &HashSet<RecordRead>) -> bool {
        self.targets().all(|target| allowed.contains(&target))
    }
}

pub(super) async fn allowed_records<'a>(
    access: &FeedAccess<'_>,
    records: impl Iterator<Item = &'a ChangeAccess>,
) -> anyhow::Result<HashSet<RecordRead>> {
    let targets = records
        .flat_map(ChangeAccess::targets)
        .collect::<HashSet<_>>();
    allow_targets(access, targets).await
}

pub(super) async fn allow_targets(
    access: &FeedAccess<'_>,
    targets: impl IntoIterator<Item = RecordRead>,
) -> anyhow::Result<HashSet<RecordRead>> {
    let targets = targets.into_iter().collect::<Vec<_>>();
    let mut allowed = HashSet::new();
    for batch in targets.chunks(QUERY_PART as usize) {
        let keys = batch
            .iter()
            .map(|target| match target {
                RecordRead::Goal(id) => ("get_goal", TargetKind::Goal, id.to_string()),
                RecordRead::Knowledge(id) => {
                    ("get_knowledge", TargetKind::KnowledgeEntry, id.to_string())
                }
                RecordRead::Request(id) => ("get_request", TargetKind::Request, id.to_string()),
                RecordRead::Task(id) => ("get_task", TargetKind::Task, encode_task_id(*id)),
            })
            .collect::<Vec<_>>();
        let calls = keys
            .iter()
            .map(|(op, kind, key)| CallContext {
                caller: access.caller,
                operation: CallOperation::Read(op),
                target: CallTarget::Object(*kind, key),
                space: None,
                person_add: None,
                new_agent: false,
                host_kind: None,
            })
            .collect::<Vec<_>>();
        let decisions = access
            .state
            .allow_caller_policy_batch(access.tx, &calls)
            .await?;
        allowed.extend(
            batch
                .iter()
                .copied()
                .zip(decisions)
                .filter_map(|(target, decision)| {
                    matches!(decision, Allowance::Allowed).then_some(target)
                }),
        );
    }
    Ok(allowed)
}
