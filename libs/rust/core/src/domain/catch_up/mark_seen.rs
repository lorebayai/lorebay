use std::cmp::max;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::slice::from_ref;
use std::time::Duration;

use chrono::{DateTime, Utc};
use lorebay_storage::{
    ErasureCause, Scope as ErasureScope, ScopeKind, covering_tombstones, guard_tombstones,
};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Cond, Expr, ExprTrait, OnConflict, Order, Query};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect,
    QueryTrait, Set,
};
use serde::Deserialize;
use tokio::time::{Instant, timeout_at};
use utoipa::ToSchema;
use uuid::Uuid;

use super::as_of::{AsOf, CardSpan, ReadKind};
use super::feed::{FeedError, FeedFilters};
use super::feed_query::{
    FeedAccess, FeedSpace, ObjectIds, RecordRead, allow_targets, card_matches, feed_access,
    first_permitted_change, not_seen, readable_changes,
};
use super::grouping::LIVE_INSTANCE;
use super::seen_reads::{
    ChangeCursor, HORIZON, OPERATION as READ_OPERATION, Reader, RecentChange, SeenMutes,
    require_seen_state,
};
use crate::domain::space_access::{SpaceAccessError, tenant_space};
use crate::domain::stored::require_stored_id;
use crate::entity::{
    indexed_change as change, last_look, seen_change as seen, space, space_knowledge as knowledge,
    space_knowledge_proposal as proposal, space_person_request as request, space_task as task,
};
use crate::repository::{MemberRepository, PersonRepository, SpaceRepository};
use crate::{
    CallTarget, Caller, CallerError, Hint, LibraryState, OperationHandle, Scope, TargetSpace,
    Write, WriteOperation, decode_task_id, lock_tenant_for_write,
};
use change::Column as C;

const PART: usize = 1_000;
const INVALID_POSITION: FeedError =
    FeedError::Invalid("as_of", "Give the position from the seen-state read.");

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SeenMark {
    All {
        as_of: String,
        space: Option<String>,
        goal: Option<String>,
        task: Option<String>,
        filters: Option<SeenMarkFilters>,
        mutes: Option<SeenMutes>,
    },
    Card {
        #[schema(value_type = String, format = "uuid")]
        card: Uuid,
        as_of: String,
        mutes: SeenMutes,
    },
    Open {
        object: SeenObject,
        #[serde(deserialize_with = "Deserialize::deserialize")]
        #[schema(value_type = Option<String>, format = "uuid", required = true)]
        request: Option<Uuid>,
    },
    Records {
        records: Vec<String>,
    },
}

#[derive(Clone, Debug, Default, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SeenMarkFilters {
    #[schema(value_type = Option<String>, format = "uuid")]
    pub agent: Option<Uuid>,
    #[schema(value_type = Option<String>, format = "uuid")]
    pub person: Option<Uuid>,
    #[serde(default, rename = "kind")]
    pub kinds: BTreeSet<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SeenObject {
    pub kind: String,
    pub id: String,
}

/// Marks the web session's currently readable changes in independently committed parts.
pub async fn mark_seen(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    space: Option<&str>,
    mark: SeenMark,
) -> Result<u64, FeedError> {
    mark_seen_and_drain(state, caller, (namespace, space), mark, async {}).await
}

/// Attempts to deliver committed hints within the mark's request budget.
pub async fn mark_seen_and_drain(
    state: &LibraryState,
    caller: &Caller,
    (namespace, space): (&str, Option<&str>),
    mark: SeenMark,
    drain: impl Future<Output = ()>,
) -> Result<u64, FeedError> {
    require_seen_state(state, caller)?;
    let writer = Marker {
        state,
        caller,
        namespace,
        space,
        person: require_stored_id(caller.person_id())?,
        tenant: require_stored_id(&caller.tenant_id)?,
        account: require_stored_id(
            caller
                .account_id
                .as_deref()
                .ok_or(CallerError::AccountDeleted)?,
        )?,
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let (marked, published) = timeout_at(deadline, writer.run(&mark))
        .await
        .map_err(|_| FeedError::Timeout)??;
    if published {
        let _ = timeout_at(deadline, drain).await;
    }
    Ok(marked)
}

struct Marker<'a> {
    state: &'a LibraryState,
    caller: &'a Caller,
    namespace: &'a str,
    space: Option<&'a str>,
    person: Uuid,
    tenant: Uuid,
    account: Uuid,
}

#[derive(Default)]
struct Progress {
    marked: u64,
    changed: bool,
    revision: Option<i64>,
    published: bool,
}

struct Part {
    written: u64,
    changed: bool,
    revision: Option<i64>,
    next: Option<ChangeCursor>,
}

struct SealedMark {
    token: AsOf,
    space: Option<Uuid>,
    card: Option<CardSpan>,
}

#[derive(thiserror::Error, Debug)]
enum SealedPartError {
    #[error(transparent)]
    Feed(#[from] FeedError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("The mark can no longer write in this space")]
    Skipped,
}

impl Marker<'_> {
    async fn run(&self, mark: &SeenMark) -> Result<(u64, bool), FeedError> {
        if matches!(mark, SeenMark::All { .. } | SeenMark::Card { .. }) {
            self.run_sealed(mark).await
        } else {
            self.run_direct(mark).await
        }
    }

    async fn run_direct(&self, mark: &SeenMark) -> Result<(u64, bool), FeedError> {
        let mut progress = Progress::default();
        let mut position = (None, None);
        let now = self.state.read_time();
        loop {
            let (id, part) = self
                .state
                .run_write(async |write| {
                    let (id, part) = self.direct_part(write, mark, position, now).await?;
                    progress.add(&part);
                    if part.next.is_none() {
                        self.publish(write, &mut progress).await?;
                    }
                    write.finish_without_record();
                    Ok::<_, FeedError>((id, part))
                })
                .await?;
            position = (Some(id), part.next);
            if part.next.is_none() {
                return Ok((progress.marked, progress.published));
            }
        }
    }

    async fn run_sealed(&self, mark: &SeenMark) -> Result<(u64, bool), FeedError> {
        let sealed = self.sealed_mark(mark).await?;
        let proof = sealed
            .card
            .as_ref()
            .map_or(&sealed.token.coverage, |card| &card.coverage);
        let mut progress = Progress::default();
        let mut attempted = false;
        let since = max(self.state.read_time(), sealed.token.read_at) - HORIZON;
        if let Some(newest) = proof.newest.filter(|newest| *newest >= since) {
            let mut orders = proof.spans.iter().flat_map(|(&first, &last)| first..=last);
            loop {
                let batch = orders.by_ref().take(PART).collect::<Vec<_>>();
                if batch.is_empty() {
                    break;
                }
                let pending = self.pending(&sealed, &batch, (since, newest)).await?;
                attempted |= !pending.is_empty();
                self.mark_pending((mark, &sealed), pending, &mut progress)
                    .await?;
            }
        }
        if !attempted {
            self.run_sealed_part(mark, &sealed, sealed.space, &[])
                .await?;
        }
        if progress.changed && self.state.live_bus.is_some() {
            self.state
                .run_write(async |write| {
                    write.begin_server_operation_as(WriteOperation::MarkSeen)?;
                    self.publish(write, &mut progress).await?;
                    write.finish_without_record();
                    Ok::<_, FeedError>(())
                })
                .await?;
        }
        Ok((progress.marked, progress.published))
    }

    async fn mark_pending(
        &self,
        (mark, sealed): (&SeenMark, &SealedMark),
        pending: BTreeMap<Uuid, Vec<Uuid>>,
        progress: &mut Progress,
    ) -> Result<(), FeedError> {
        for (space, ids) in pending {
            if let Some(part) = self
                .run_sealed_part(mark, sealed, Some(space), &ids)
                .await?
            {
                progress.add(&part);
            }
        }
        Ok(())
    }

    async fn pending(
        &self,
        sealed: &SealedMark,
        orders: &[i64],
        (since, newest): (DateTime<Utc>, DateTime<Utc>),
    ) -> Result<BTreeMap<Uuid, Vec<Uuid>>, FeedError> {
        self.state
            .run_server_read(async |handle| {
                let mut query = change::Entity::find()
                    .filter(C::InstanceNumber.eq(sealed.token.instance))
                    .filter(C::TenantId.eq(self.tenant))
                    .filter(C::WriteOrder.is_in(orders.iter().copied()))
                    .filter(C::EventTime.between(since.fixed_offset(), newest.fixed_offset()))
                    .filter(not_seen(self.person));
                if let Some(space) = sealed.space {
                    query = query.filter(C::SpaceId.eq(space));
                }
                let mut spaces = BTreeMap::<_, Vec<_>>::new();
                for (space, change) in query
                    .select_only()
                    .columns([C::SpaceId, C::ChangeId])
                    .into_tuple::<(Uuid, Uuid)>()
                    .all(handle.transaction())
                    .await?
                {
                    spaces.entry(space).or_default().push(change);
                }
                Ok(spaces)
            })
            .await
    }

    async fn access<'a>(
        &'a self,
        handle: OperationHandle<'a>,
    ) -> Result<FeedAccess<'a>, FeedError> {
        Ok(feed_access(
            handle,
            self.state,
            self.caller,
            self.namespace,
            (self.space, READ_OPERATION),
        )
        .await?
        .0)
    }

    async fn lock_caller(&self, tx: &DatabaseTransaction) -> Result<(), FeedError> {
        self.state
            .display_accounts()
            .lock_display_account_in_transaction(tx, self.account)
            .await??;
        lock_tenant_for_write(tx, &self.caller.tenant_id).await?;
        if self.state.refresh_caller(tx, self.caller).await?.as_ref() != Some(self.caller) {
            return Err(FeedError::NotFound);
        }
        let active = PersonRepository::builder()
            .connection(tx)
            .build()
            .share_ids(
                &self.caller.tenant_id,
                &[self.caller.person_id().to_owned()],
            )
            .await?
            .into_iter()
            .any(|person| person.removed_at.is_none());
        if !active {
            return Err(FeedError::NotFound);
        }
        if !hidden(tx, &[scope(ScopeKind::Account, self.account)])
            .await?
            .is_empty()
        {
            return Err(CallerError::AccountDeleted.into());
        }
        Ok(())
    }

    async fn lock_space(
        &self,
        tx: &DatabaseTransaction,
        pinned: Option<Uuid>,
    ) -> Result<Option<(Uuid, TargetSpace, DateTimeWithTimeZone)>, FeedError> {
        let id = match self.space {
            Some(reference) if !reference.contains('\0') => {
                match tenant_space(tx, self.caller, reference).await {
                    Ok((space, _)) if pinned.is_none_or(|id| id == space.id) => space.id,
                    Ok(_) | Err(SpaceAccessError::NotFound) => return Ok(None),
                    Err(error) => return Err(error.into()),
                }
            }
            Some(_) => return Ok(None),
            None => match pinned {
                Some(id) => id,
                None => return Ok(None),
            },
        };
        let Some(space) = SpaceRepository::builder()
            .connection(tx)
            .build()
            .share_by_id(self.tenant, id)
            .await?
        else {
            return Ok(None);
        };
        let space = TargetSpace {
            id: id.to_string(),
            name: space.name,
        };
        Ok(MemberRepository::builder()
            .connection(tx)
            .build()
            .share_person(id, self.caller.person_id())
            .await?
            .filter(|member| member.tenant_id == self.tenant)
            .map(|member| (id, space, member.created_at)))
    }

    async fn readable_space(
        &self,
        access: &FeedAccess<'_>,
        (id, joined): (Uuid, DateTimeWithTimeZone),
        filters: &FeedFilters,
    ) -> Result<Option<FeedSpace>, FeedError> {
        let row = access
            .space_candidates(
                READ_OPERATION,
                Cond::all().add(space::Column::Id.eq(id)),
                Some(1),
            )
            .await?
            .pop();
        let Some(row) = row else { return Ok(None) };
        let Some(mut space) = access.readable_space(row, filters, READ_OPERATION).await? else {
            return Ok(None);
        };
        space.joined_at = Some(joined);
        Ok(Some(space))
    }

    async fn direct_part(
        &self,
        write: &mut Write<'_>,
        mark: &SeenMark,
        (pinned, cursor): (Option<Uuid>, Option<ChangeCursor>),
        opened_at: DateTime<Utc>,
    ) -> Result<(Uuid, Part), FeedError> {
        self.lock_caller(write.transaction()).await?;
        let locked = self.lock_space(write.transaction(), pinned).await?;
        let access = self.access(write.handle()).await?;
        let now = self.state.read_time();
        let reference = self.space.ok_or(FeedError::Invalid(
            "mark",
            "Give this mark on its space's path.",
        ))?;
        let (id, target, joined) = locked.ok_or(FeedError::NotFound)?;
        let filters = FeedFilters {
            space: Some(id.to_string()),
            ..Default::default()
        };
        write
            .begin_mark_seen(self.caller, CallTarget::Space(reference), Some(&target))
            .await??;
        let space = self
            .readable_space(&access, (id, joined), &filters)
            .await?
            .ok_or(FeedError::NotFound)?;
        let selection = direct_selection(&access, id, mark).await?;
        let look = selection.look.filter(|_| cursor.is_none());
        let reader = Reader {
            access,
            now,
            person: self.person,
            spaces: from_ref(&space),
            filters: &filters,
        };
        let (rows, next) = reader
            .unseen_page(
                &space,
                (None, selection.condition),
                cursor,
                (PART - usize::from(look.is_some())) as u64,
            )
            .await?;
        let mut part = self
            .persist(
                &reader,
                &space,
                (rows, &selection.records),
                look.map(|id| (id, opened_at)),
            )
            .await?;
        part.next = next;
        Ok((id, part))
    }

    async fn run_sealed_part(
        &self,
        mark: &SeenMark,
        sealed: &SealedMark,
        id: Option<Uuid>,
        changes: &[Uuid],
    ) -> Result<Option<Part>, FeedError> {
        let result = self
            .state
            .run_write(async |write| {
                let part = self.sealed_part(write, (mark, sealed), id, changes).await?;
                if part.is_none() && id.is_some() {
                    return Err(SealedPartError::Skipped);
                }
                write.finish_without_record();
                Ok(part)
            })
            .await;
        match result {
            Ok(part) => Ok(part),
            Err(SealedPartError::Skipped) => Ok(None),
            Err(SealedPartError::Feed(error)) => Err(error),
            Err(SealedPartError::Internal(error)) => Err(error.into()),
        }
    }

    async fn sealed_part(
        &self,
        write: &mut Write<'_>,
        (mark, sealed): (&SeenMark, &SealedMark),
        id: Option<Uuid>,
        changes: &[Uuid],
    ) -> Result<Option<Part>, FeedError> {
        self.lock_caller(write.transaction()).await?;
        let locked = self.lock_space(write.transaction(), id).await?;
        let access = self.access(write.handle()).await?;
        if id.is_none() {
            write
                .begin_mark_seen(self.caller, CallTarget::None, None)
                .await??;
            return Ok(None);
        }
        let Some((id, target, joined)) = locked else {
            return self.unavailable_space();
        };
        let route = self.space.map_or(CallTarget::None, CallTarget::Space);
        write
            .begin_mark_seen(self.caller, route, Some(&target))
            .await??;
        let filters = &sealed.token.filters;
        let Some(space) = self.readable_space(&access, (id, joined), filters).await? else {
            return self.unavailable_space();
        };
        let (condition, task) = sealed.selection(&access, mark, &space).await?;
        let reader = Reader {
            access,
            now: max(self.state.read_time(), sealed.token.read_at),
            person: self.person,
            spaces: from_ref(&space),
            filters,
        };
        let (rows, _) = reader
            .unseen_page(
                &space,
                (
                    None,
                    condition.add(C::ChangeId.is_in(changes.iter().copied())),
                ),
                None,
                PART as u64,
            )
            .await?;
        if rows.is_empty()
            && let Some(card) = &sealed.card
        {
            check_card_endpoint(&reader.access, &space, filters, card).await?;
        }
        Ok(Some(
            self.persist(&reader, &space, (rows, task.as_slice()), None)
                .await?,
        ))
    }

    fn unavailable_space(&self) -> Result<Option<Part>, FeedError> {
        if self.space.is_some() {
            return Err(FeedError::NotFound);
        }
        Ok(None)
    }

    async fn persist(
        &self,
        reader: &Reader<'_>,
        space: &FeedSpace,
        (mut rows, records): (Vec<RecentChange>, &[Uuid]),
        look: Option<(Uuid, DateTime<Utc>)>,
    ) -> Result<Part, FeedError> {
        let access = &reader.access;
        let id = space.identity.id;
        let scopes = [
            scope(ScopeKind::Account, self.account),
            scope(ScopeKind::Tenant, access.tenant),
            scope(ScopeKind::Space, id),
        ];
        let guarded = scopes
            .into_iter()
            .chain(records.iter().map(|&id| scope(ScopeKind::Record, id)))
            .chain(rows.iter().flat_map(change_scopes))
            .collect::<Vec<_>>();
        guard_tombstones(access.tx, guarded.iter().copied())
            .await
            .map_err(anyhow::Error::from)?;
        let expired = hidden(access.tx, &guarded).await?;
        if expired.contains(&scopes[0]) {
            return Err(CallerError::AccountDeleted.into());
        }
        if scopes[1..].iter().any(|scope| expired.contains(scope))
            || records
                .iter()
                .any(|&id| expired.contains(&scope(ScopeKind::Record, id)))
        {
            return Err(FeedError::NotFound);
        }
        rows.retain(|row| change_scopes(row).all(|scope| !expired.contains(&scope)));
        let written = self.insert(reader, space, rows).await?;
        let looked = match look {
            Some((task, at)) => self.last_look(access, task, id, at.fixed_offset()).await?,
            None => false,
        };
        let changed = written > 0 || looked;
        let revision = if changed {
            self.state
                .display_accounts()
                .raise_display_revision_in_transaction(access.tx, self.account)
                .await?
        } else {
            None
        };
        Ok(Part {
            written,
            changed,
            revision,
            next: None,
        })
    }

    async fn publish(&self, write: &Write<'_>, progress: &mut Progress) -> Result<(), FeedError> {
        if let Some(bus) = &self.state.live_bus
            && progress.changed
        {
            let hint = Hint {
                scope: Scope::Account {
                    account_id: self.account,
                },
                kinds: ["display".into(), "feed".into()].into(),
            }
            .with_display_revision(progress.revision);
            bus.publish(write.transaction(), &[hint]).await?;
            progress.published = true;
        }
        Ok(())
    }

    async fn sealed_mark(&self, mark: &SeenMark) -> Result<SealedMark, FeedError> {
        self.state
            .run_server_read(async |handle| {
                let access = self.access(handle).await?;
                let (encoded, card) = match mark {
                    SeenMark::All { as_of, .. } => (as_of, None),
                    SeenMark::Card { as_of, card, .. } => (as_of, Some(*card)),
                    _ => return Err(INVALID_POSITION),
                };
                let mut token = AsOf::open(&access, self.person, encoded)?;
                // TODO(#1186): Translate exact coverage before a rebuilt instance replaces the live one.
                if token.instance != LIVE_INSTANCE {
                    return Err(INVALID_POSITION);
                }
                let space = if let Some(reference) = self.space {
                    Some(access.space_id(reference).await?)
                } else {
                    None
                };
                let card = if let Some(id) = card {
                    Some(card_span(mark, &mut token, space, id)?)
                } else {
                    check_all(&access, mark, &token, space).await?;
                    None
                };
                Ok(SealedMark { token, space, card })
            })
            .await
    }

    async fn insert(
        &self,
        reader: &Reader<'_>,
        space: &FeedSpace,
        rows: Vec<RecentChange>,
    ) -> Result<u64, FeedError> {
        if rows.is_empty() {
            return Ok(0);
        }
        let access = &reader.access;
        let changes = readable_changes(access.tenant, None, reader.filters, from_ref(space))
            .filter(C::SpaceId.eq(space.identity.id))
            .filter(C::ChangeId.is_in(rows.into_iter().map(|row| row.change_id)))
            .select_only()
            .column(C::TenantId)
            .expr_as(Expr::val(self.person), "person_id")
            .expr_as(Expr::val(self.account), "account_id")
            .columns([C::ChangeId, C::SpaceId, C::EventTime])
            .expr_as(Expr::val(reader.now.fixed_offset()), "seen_at")
            .into_query();
        use seen::Column as S;
        let insert = Query::insert()
            .into_table(seen::Entity)
            .columns([
                S::TenantId,
                S::PersonId,
                S::AccountId,
                S::ChangeId,
                S::SpaceId,
                S::EventTime,
                S::SeenAt,
            ])
            .select_from(changes)
            .map_err(anyhow::Error::from)?
            .on_conflict(
                OnConflict::columns([S::TenantId, S::PersonId, S::ChangeId])
                    .do_nothing()
                    .to_owned(),
            )
            .to_owned();
        Ok(access.tx.execute(&insert).await?.rows_affected())
    }

    async fn last_look(
        &self,
        access: &FeedAccess<'_>,
        object: Uuid,
        space: Uuid,
        now: DateTimeWithTimeZone,
    ) -> Result<bool, FeedError> {
        Ok(last_look::Entity::insert(last_look::ActiveModel {
            tenant_id: Set(access.tenant),
            person_id: Set(self.person),
            account_id: Set(self.account),
            object_id: Set(object),
            outermost_id: Set(object),
            space_id: Set(space),
            looked_at: Set(now),
        })
        .on_conflict(
            OnConflict::columns([
                last_look::Column::TenantId,
                last_look::Column::PersonId,
                last_look::Column::ObjectId,
            ])
            .update_column(last_look::Column::LookedAt)
            .action_and_where(Expr::col((last_look::Entity, last_look::Column::LookedAt)).lt(now))
            .to_owned(),
        )
        .exec_without_returning(access.tx)
        .await?
            > 0)
    }
}

impl Progress {
    fn add(&mut self, part: &Part) {
        self.marked += part.written;
        self.changed |= part.changed;
        self.revision = max(self.revision, part.revision);
    }
}

impl SealedMark {
    async fn selection(
        &self,
        access: &FeedAccess<'_>,
        mark: &SeenMark,
        space: &FeedSpace,
    ) -> Result<(Cond, Option<Uuid>), FeedError> {
        let id = space.identity.id;
        let order =
            i64::from_str_radix(&self.token.write_order, 16).map_err(|_| INVALID_POSITION)?;
        let bound = Cond::all().add(C::WriteOrder.lte(order));
        if let Some(card) = &self.card {
            return Ok((bound.add(card_changes(access.tenant, id, card)), None));
        }
        if let SeenMark::All {
            task: Some(task), ..
        } = mark
        {
            let confirmed = access
                .live_task(OperationHandle::Write(access.tx), id, task)
                .await?;
            if self.token.target != Some(confirmed) {
                return Err(INVALID_POSITION);
            }
            return Ok((bound.add(C::TaskId.eq(confirmed)), Some(confirmed)));
        }
        Ok((bound, None))
    }
}

fn card_changes(tenant: Uuid, space: Uuid, card: &CardSpan) -> Cond {
    Cond::all()
        .add(card_matches(tenant, space, card.id))
        .add(C::EventTime.between(card.first.fixed_offset(), card.last.fixed_offset()))
}

async fn check_card_endpoint(
    access: &FeedAccess<'_>,
    space: &FeedSpace,
    filters: &FeedFilters,
    card: &CardSpan,
) -> Result<(), FeedError> {
    let id = space.identity.id;
    let endpoint = readable_changes(access.tenant, None, filters, from_ref(space))
        .filter(C::SpaceId.eq(id))
        .filter(C::ChangeId.eq(card.endpoint))
        .filter(card_changes(access.tenant, id, card));
    first_permitted_change(access, endpoint, Order::Desc)
        .await?
        .ok_or(FeedError::NotFound)?;
    Ok(())
}

fn card_span(
    mark: &SeenMark,
    token: &mut AsOf,
    space: Option<Uuid>,
    card: Uuid,
) -> Result<CardSpan, FeedError> {
    let Some(space) = space else {
        return Err(FeedError::Invalid(
            "mark",
            "Give this mark on its space's path.",
        ));
    };
    if !matches!(mark, SeenMark::Card { mutes, .. } if *mutes == token.mutes)
        || token
            .filters
            .space
            .as_ref()
            .is_some_and(|id| id != &space.to_string())
    {
        return Err(INVALID_POSITION);
    }
    let index = token
        .cards
        .iter()
        .position(|span| span.id == card)
        .ok_or(INVALID_POSITION)?;
    Ok(token.cards.swap_remove(index))
}

async fn check_all(
    access: &FeedAccess<'_>,
    mark: &SeenMark,
    token: &AsOf,
    space: Option<Uuid>,
) -> Result<(), FeedError> {
    let SeenMark::All {
        space: filter_space,
        goal,
        task,
        filters,
        mutes,
        ..
    } = mark
    else {
        return Err(INVALID_POSITION);
    };
    if let Some(reference) = filter_space {
        match access.space_id(reference).await {
            Ok(id) if space == Some(id) => {}
            Ok(_) | Err(FeedError::NotFound) => return Err(INVALID_POSITION),
            Err(error) => return Err(error),
        }
    }
    let supplied = filters.clone().unwrap_or_default();
    let filters = FeedFilters {
        space: space.map(|id| id.to_string()),
        goal: goal.clone(),
        agent: supplied.agent,
        person: supplied.person,
        kinds: supplied.kinds,
        ..Default::default()
    };
    filters.validate()?;
    if token.filters != filters || token.mutes != mutes.unwrap_or_default() {
        return Err(INVALID_POSITION);
    }
    match (&token.read_kind, token.target, task, space) {
        (ReadKind::UnseenCards, None, None, _) if mutes.is_some() => Ok(()),
        (ReadKind::LiveView, Some(_), Some(_), Some(_)) => Ok(()),
        _ => Err(INVALID_POSITION),
    }
}

struct DirectSelection {
    condition: Cond,
    records: Vec<Uuid>,
    look: Option<Uuid>,
}

async fn direct_selection(
    access: &FeedAccess<'_>,
    space: Uuid,
    mark: &SeenMark,
) -> Result<DirectSelection, FeedError> {
    match mark {
        SeenMark::Open { object, request } => {
            let item @ (kind, id) = resolve_open(access, space, object).await?;
            let mut records = vec![id];
            let mut condition = Cond::any().add(C::ObjectKind.eq(kind).and(C::ObjectId.eq(id)));
            if let Some(request) = request {
                check_request(access, space, item, *request).await?;
                records.push(*request);
                condition = condition.add(C::Kind.eq("answers").and(C::RequestId.eq(*request)));
            }
            Ok(DirectSelection {
                condition,
                records,
                look: (kind == "task").then_some(id),
            })
        }
        SeenMark::Records { records } => {
            if !(1..=PART).contains(&records.len()) {
                return Err(FeedError::Invalid(
                    "records",
                    "Give 1 to 1,000 public record IDs.",
                ));
            }
            let keys = ObjectIds::parse(
                records,
                FeedError::Invalid("records", "Give public record IDs."),
            )?;
            let resolved = resolve_records(access, space, &keys).await?;
            Ok(DirectSelection {
                condition: keys.condition(),
                records: resolved.into_iter().map(|(_, id)| id).collect(),
                look: None,
            })
        }
        _ => Err(INVALID_POSITION),
    }
}

async fn resolve_open(
    access: &FeedAccess<'_>,
    space: Uuid,
    object: &SeenObject,
) -> Result<(&'static str, Uuid), FeedError> {
    let invalid = FeedError::Invalid("object", "Give a supported object kind and its public ID.");
    match object.kind.as_str() {
        "task" if decode_task_id(&object.id).is_some() => {
            let id = access
                .live_task(OperationHandle::Write(access.tx), space, &object.id)
                .await?;
            Ok(("task", id))
        }
        "knowledge" | "request" | "space" => {
            let key = ObjectIds::parse(from_ref(&object.id), invalid)?;
            resolve_records(access, space, &key)
                .await?
                .pop()
                .filter(|(kind, _)| *kind == object.kind)
                .ok_or(FeedError::NotFound)
        }
        "goal" => Err(FeedError::NotFound),
        _ => Err(invalid),
    }
}

async fn resolve_records(
    access: &FeedAccess<'_>,
    space: Uuid,
    keys: &ObjectIds,
) -> Result<Vec<(&'static str, Uuid)>, FeedError> {
    let ObjectIds {
        tasks,
        other: objects,
    } = keys;
    let task_rows = task::Entity::find()
        .select_only()
        .columns([task::Column::Id, task::Column::RandomId])
        .filter(task::Column::TenantId.eq(access.tenant))
        .filter(task::Column::SpaceId.eq(space))
        .filter(task::Column::RandomId.is_in(tasks.iter().copied()))
        .into_tuple::<(Uuid, Uuid)>()
        .all(access.tx)
        .await?;
    let entries = knowledge::Entity::find()
        .select_only()
        .column(knowledge::Column::Id)
        .filter(knowledge::Column::TenantId.eq(access.tenant))
        .filter(knowledge::Column::SpaceId.eq(space))
        .filter(knowledge::Column::Id.is_in(objects.iter().copied()))
        .into_tuple::<Uuid>()
        .all(access.tx)
        .await?;
    let requests = request::Entity::find()
        .select_only()
        .column(request::Column::Id)
        .filter(request::Column::TenantId.eq(access.tenant))
        .filter(request::Column::SpaceId.eq(space))
        .filter(request::Column::Id.is_in(objects.iter().copied()))
        .into_tuple::<Uuid>()
        .all(access.tx)
        .await?;
    let explicit_space = objects.contains(&space).then_some(("space", space));
    let targets = task_rows
        .iter()
        .map(|&(_, key)| RecordRead::Task(key))
        .chain(entries.iter().copied().map(RecordRead::Knowledge))
        .chain(requests.iter().copied().map(RecordRead::Request))
        .collect::<HashSet<_>>();
    if tasks.len() + objects.len() != targets.len() + usize::from(explicit_space.is_some())
        || allow_targets(access, targets.iter().copied()).await? != targets
    {
        return Err(FeedError::NotFound);
    }
    Ok(task_rows
        .into_iter()
        .map(|(id, _)| ("task", id))
        .chain(entries.into_iter().map(|id| ("knowledge", id)))
        .chain(requests.into_iter().map(|id| ("request", id)))
        .chain(explicit_space)
        .collect())
}

async fn check_request(
    access: &FeedAccess<'_>,
    space: Uuid,
    (kind, id): (&str, Uuid),
    request_id: Uuid,
) -> Result<(), FeedError> {
    let row = request::Entity::find_by_id(request_id)
        .filter(request::Column::TenantId.eq(access.tenant))
        .filter(request::Column::SpaceId.eq(space))
        .one(access.tx)
        .await?
        .ok_or(FeedError::NotFound)?;
    let own = match kind {
        "task" => row.from_task_id == Some(id),
        "request" => row.id == id,
        "knowledge" => proposal::Entity::find()
            .filter(proposal::Column::TenantId.eq(access.tenant))
            .filter(proposal::Column::SpaceId.eq(space))
            .filter(proposal::Column::RequestId.eq(request_id))
            .filter(proposal::Column::KnowledgeId.eq(id))
            .one(access.tx)
            .await?
            .is_some(),
        _ => false,
    };
    if !own
        || allow_targets(access, [RecordRead::Request(row.id)])
            .await?
            .is_empty()
    {
        return Err(FeedError::NotFound);
    }
    Ok(())
}

fn scope(kind: ScopeKind, id: Uuid) -> ErasureScope {
    ErasureScope { kind, id }
}

fn change_scopes(row: &RecentChange) -> impl Iterator<Item = ErasureScope> + '_ {
    [
        Some(scope(ScopeKind::Record, row.access.record_id)),
        row.outermost_id.map(|id| scope(ScopeKind::Record, id)),
        row.version_id.map(|id| scope(ScopeKind::Version, id)),
    ]
    .into_iter()
    .flatten()
}

async fn hidden(
    tx: &sea_orm::DatabaseTransaction,
    scopes: &[ErasureScope],
) -> Result<HashSet<ErasureScope>, FeedError> {
    Ok(covering_tombstones(tx, scopes)
        .await
        .map_err(anyhow::Error::from)?
        .into_iter()
        .filter(|row| row.cause != ErasureCause::Removal)
        .map(|row| row.scope)
        .collect())
}
