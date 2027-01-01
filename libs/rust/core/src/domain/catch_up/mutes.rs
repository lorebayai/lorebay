use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::SystemTime;

use chrono::Utc;
use lorebay_http::{IdempotencyError, KeyedWrite, find_write_run};
use lorebay_messages::message;
use lorebay_storage::{
    ErasureCause, Scope as ErasureScope, ScopeKind, covering_tombstones, non_removal_tombstones,
};
use lorebay_types::{SortKey, sha256_hex};
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr,
    EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::feed::{FeedError, FeedPosition, wire_time};
use super::feed_query::{check_feed_policy, col};
use crate::domain::display_caller::{
    guard_display_scopes, hint_display_account, lock_display_caller,
};
use crate::domain::id::primary_key;
use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::request_decide::live_database_now;
use crate::domain::space_access::{
    READ_ROLES, SpaceAccessError, check_active_person, check_caller_namespace, check_space,
    read_operation_allowed,
};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::waiting_requests::waiting_repository;
use crate::entity::{member, mute, space};
use crate::repository::{GoalRepository, PersonRepository, WaitingAccess, reader_spaces_within};
use crate::{
    Allowance, CallContext, CallOperation, CallTarget, Caller, CallerError, LibraryState,
    OperationAccess, OperationHandle, Page, TargetKind, Write, WriteOperation, messages,
};

pub const MUTES_SURFACE: lorebay_types::Surface = lorebay_types::Surface("mutes");

const MUTE_LOCK_CLASS: i32 = 0x6375_6d74;
const TOMBSTONE_BATCH: usize = 250;
const SPACE_MEMBER_BATCH: usize = 100;

/// What a person muted in their Feed, Activity, seen state, and digest.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MuteTarget {
    Agent {
        #[schema(value_type = String, format = "uuid")]
        id: Uuid,
    },
    Goal {
        #[schema(value_type = String, format = "uuid")]
        id: Uuid,
        #[schema(value_type = String, format = "uuid")]
        space: Uuid,
    },
}

/// One mute entry returned by `list_mutes` and `add_mute`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedMute {
    #[schema(value_type = String, format = "uuid")]
    pub id: Uuid,
    pub target: MuteTarget,
    #[schema(format = DateTime)]
    pub created_at: String,
}

/// Input accepted by `add_mute`: either `agent` or `goal`, never neither or both.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MuteInput {
    #[builder(default = None)]
    pub agent: Option<Uuid>,
    #[builder(default = None)]
    pub goal: Option<Uuid>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TargetInput {
    Agent(Uuid),
    Goal(Uuid),
}

impl MuteInput {
    fn validate(self) -> Result<TargetInput, FeedError> {
        match (self.agent, self.goal) {
            (Some(id), None) => Ok(TargetInput::Agent(id)),
            (None, Some(id)) => Ok(TargetInput::Goal(id)),
            _ => Err(FeedError::Invalid(
                "target",
                message!(messages, "core-validation-failed-mute-target"),
            )),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct ActiveMutes {
    pub agents: BTreeSet<Uuid>,
    pub goals: BTreeSet<Uuid>,
    pub goal_spaces: HashMap<Uuid, Uuid>,
    pub waiting_requests: BTreeSet<Uuid>,
}

/// Checks whether the `mutes` surface is released on this server.
pub fn require_mutes_released(state: &LibraryState) -> Result<(), FeedError> {
    if !state.settings().released.contains(MUTES_SURFACE) {
        return Err(FeedError::MutesUnsupported);
    }
    Ok(())
}

/// Lists the caller's non-tombstoned mutes in `namespace`, newest first.
pub async fn list_mutes(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    position: FeedPosition,
) -> Result<Page<FeedMute>, FeedError> {
    require_mutes_released(state)?;
    let pages = state.settings().core.pages;
    let limit = validate_mute_limit(position.limit, (pages.list, pages.largest))?;
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let tenant_row = check_caller_namespace(tx, caller, namespace).await?;
            require_feed_person(tx, caller).await?;
            check_feed_policy(tx, state, caller, CallTarget::None, "list_mutes").await?;
            check_active_person(handle, caller).await?;
            let tenant = require_stored_id(&tenant_row.id)?;
            let person = require_stored_id(caller.person_id())?;
            let binding = cursor_binding(format!("feed_mutes:{tenant}"), 1, caller);
            let boundary = decode_mute_cursor(&binding, position.cursor.as_deref())?;
            let mut rows = load_person_mutes(tx, tenant, person, caller.token_space()).await?;
            if let Some((bound_at, bound_id)) = boundary {
                rows.retain(|row| {
                    (SystemTime::from(row.created_at.to_utc()), row.id) < (bound_at, bound_id)
                });
            }
            let has_more = rows.len() > limit;
            rows.truncate(limit);
            let next_cursor = if has_more {
                rows.last().map(|row| {
                    encode_keyset(
                        &binding,
                        SortKey::Time(SystemTime::from(row.created_at.to_utc())),
                        row.id,
                    )
                })
            } else {
                None
            };
            Ok(Page::builder()
                .items(rows.into_iter().map(mute_from_model).collect::<Vec<_>>())
                .next_cursor(next_cursor)
                .build())
        })
        .await
}

/// Mutes one agent or goal for the calling person in `namespace`.
/// Returns `(created, mute)` where `created` is `false` when the mute already existed.
pub async fn add_mute(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    input: MuteInput,
) -> Result<(bool, FeedMute), FeedError> {
    require_mutes_released(write.state())?;
    let tenant_row = check_caller_namespace(write.transaction(), caller, namespace).await?;
    require_feed_person(write.transaction(), caller).await?;
    let target = input.validate()?;
    let goal_str;
    let call_target = match target {
        TargetInput::Agent(_) => CallTarget::None,
        TargetInput::Goal(id) => {
            goal_str = id.to_string();
            CallTarget::Object(TargetKind::Goal, &goal_str)
        }
    };
    write
        .begin_operation(caller, WriteOperation::AddMute, call_target)
        .await??;
    let tenant = require_stored_id(&tenant_row.id)?;
    let person = require_stored_id(caller.person_id())?;
    let account = require_stored_id(
        caller
            .account_id
            .as_deref()
            .ok_or(CallerError::AccountDeleted)?,
    )?;
    if !lock_display_caller::<FeedError>(write.state(), write.transaction(), caller, account)
        .await?
    {
        return Err(FeedError::NotFound);
    }
    lock_person_mutes(write.transaction(), tenant, person).await?;
    let (space_id, scopes) =
        verify_mute_target(write, caller, (tenant, person, account), target).await?;
    if !guard_display_scopes::<FeedError>(write.transaction(), &scopes).await? {
        return Err(FeedError::NotFound);
    }
    if let Some(existing) = find_existing_mute(write.transaction(), tenant, person, target).await? {
        write.finish_without_record();
        return Ok((false, mute_from_model(existing)));
    }
    let active = load_person_mutes(write.transaction(), tenant, person, None).await?;
    let max = write.state().settings().core.spaces.feed_mutes;
    if active.len() >= max {
        return Err(FeedError::TooManyMutes {
            count: max,
            namespace: tenant_row.name,
        });
    }
    let model = insert_mute(write, (tenant, person, account), target, space_id).await?;
    hint_display_account(write, account, &["display", "feed"]).await?;
    write.finish_without_record();
    Ok((true, mute_from_model(model)))
}

/// Removes one of the calling person's mutes in `namespace`.
pub async fn remove_mute(
    write: &mut Write<'_>,
    caller: &Caller,
    namespace: &str,
    mute_id: &str,
) -> Result<(), FeedError> {
    require_mutes_released(write.state())?;
    let tenant_row = check_caller_namespace(write.transaction(), caller, namespace).await?;
    require_feed_person(write.transaction(), caller).await?;
    let tenant = require_stored_id(&tenant_row.id)?;
    let person = require_stored_id(caller.person_id())?;
    let owned = find_owned_mute(write.transaction(), tenant, person, mute_id).await?;
    let goal_str;
    let call_target = match owned.as_ref().and_then(|row| row.goal_id) {
        Some(goal_id) => {
            goal_str = goal_id.to_string();
            CallTarget::Object(TargetKind::Goal, &goal_str)
        }
        None => CallTarget::None,
    };
    write
        .begin_operation(caller, WriteOperation::RemoveMute, call_target)
        .await??;
    let account = require_stored_id(
        caller
            .account_id
            .as_deref()
            .ok_or(CallerError::AccountDeleted)?,
    )?;
    if !lock_display_caller::<FeedError>(write.state(), write.transaction(), caller, account)
        .await?
    {
        return Err(FeedError::NotFound);
    }
    lock_person_mutes(write.transaction(), tenant, person).await?;
    let Some(row) = find_owned_mute(write.transaction(), tenant, person, mute_id).await? else {
        return Err(FeedError::NotFound);
    };
    let scopes = mute_scopes(account, &row);
    if !guard_display_scopes::<FeedError>(write.transaction(), &scopes).await? {
        return Err(FeedError::NotFound);
    }
    mute::Entity::delete_by_id(row.id)
        .exec(write.transaction())
        .await?;
    hint_display_account(write, account, &["display", "feed"]).await?;
    write.finish_without_record();
    Ok(())
}

/// Resolves an owned mute's goal target before authorization, falling back to a recorded
/// idempotent outcome once the mute row is gone.
pub async fn prepare_mute_remove(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    mute_id: &str,
    keyed: Option<&KeyedWrite>,
) -> Result<Option<Uuid>, FeedError> {
    require_mutes_released(state)?;
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let tenant_row = check_caller_namespace(tx, caller, namespace).await?;
            require_feed_person(tx, caller).await?;
            let tenant = require_stored_id(&tenant_row.id)?;
            let person = require_stored_id(caller.person_id())?;
            if let Some(row) = find_owned_mute(tx, tenant, person, mute_id).await? {
                return Ok(row.goal_id);
            }
            if let Some(keyed) = keyed {
                match find_write_run(tx, keyed).await {
                    Ok(Some(run)) => return Ok(run.outcome.result_ids.first().copied()),
                    Ok(None) => return Ok(None),
                    Err(IdempotencyError::Database(error)) => return Err(error.into()),
                    Err(_) => return Ok(None),
                }
            }
            Ok(None)
        })
        .await
}

async fn find_owned_mute(
    tx: &impl ConnectionTrait,
    tenant: Uuid,
    person: Uuid,
    mute_id: &str,
) -> Result<Option<mute::Model>, DbErr> {
    let Ok(id) = Uuid::parse_str(mute_id) else {
        return Ok(None);
    };
    mute::Entity::find_by_id(id)
        .filter(mute::Column::TenantId.eq(tenant))
        .filter(mute::Column::PersonId.eq(person))
        .one(tx)
        .await
}

/// Re-reads one mute by ID for idempotent POST replay.
pub async fn replay_mute(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
    mute_id: Uuid,
) -> Result<FeedMute, FeedError> {
    require_mutes_released(state)?;
    state
        .run_server_read(async |handle| {
            let (tenant, person) = verify_mute_replay_caller(handle, caller, namespace).await?;
            load_person_mutes(handle.transaction(), tenant, person, caller.token_space())
                .await?
                .into_iter()
                .find(|row| row.id == mute_id)
                .map(mute_from_model)
                .ok_or(FeedError::NotFound)
        })
        .await
}

/// Verifies namespace, person caller, and active membership for an idempotent DELETE replay.
pub async fn replay_mute_remove(
    state: &LibraryState,
    caller: &Caller,
    namespace: &str,
) -> Result<(), FeedError> {
    require_mutes_released(state)?;
    state
        .run_server_read(async |handle| {
            verify_mute_replay_caller(handle, caller, namespace).await?;
            Ok(())
        })
        .await
}

async fn verify_mute_replay_caller(
    handle: OperationHandle<'_>,
    caller: &Caller,
    namespace: &str,
) -> Result<(Uuid, Uuid), FeedError> {
    let tx = handle.transaction();
    let tenant_row = check_caller_namespace(tx, caller, namespace).await?;
    require_feed_person(tx, caller).await?;
    check_active_person(handle, caller).await?;
    let tenant = require_stored_id(&tenant_row.id)?;
    let person = require_stored_id(caller.person_id())?;
    Ok((tenant, person))
}

/// Returns `true` when `caller` is a person; agents receive `caller.person_only` naming their sponsor.
pub(super) async fn require_feed_person(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), FeedError> {
    if !caller.is_agent() {
        return Ok(());
    }
    let sponsor = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .map(|person| person.name);
    Err(FeedError::PersonOnly(sponsor))
}

impl ActiveMutes {
    /// Loads the caller's active non-tombstoned mutes (and waiting request IDs when requested).
    /// Returns `None` for agent callers or when the person has no mutes.
    pub(crate) async fn load(
        tx: &DatabaseTransaction,
        caller: &Caller,
        tenant: Uuid,
        with_waiting: bool,
    ) -> Result<Option<Self>, FeedError> {
        if caller.is_agent() {
            return Ok(None);
        }
        let person = require_stored_id(caller.person_id())?;
        let rows = load_person_mutes(tx, tenant, person, None).await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut active = Self::default();
        for row in rows {
            if let Some(agent_id) = row.agent_id {
                active.agents.insert(agent_id);
            } else if let (Some(goal_id), Some(space_id)) = (row.goal_id, row.space_id) {
                active.goals.insert(goal_id);
                active.goal_spaces.insert(goal_id, space_id);
            }
        }
        if with_waiting {
            let now = live_database_now(tx).await?;
            let ids = waiting_repository(
                tx,
                caller,
                (caller.token_space(), None),
                WaitingAccess::Person,
                now,
            )
            .await
            .map_err(waiting_error)?
            .waiting_ids()
            .await?;
            active.waiting_requests.extend(ids);
        }
        Ok(Some(active))
    }
}

/// Loads non-tombstoned mutes for `(tenant, person)` newest first.
pub(crate) async fn load_person_mutes(
    tx: &impl ConnectionTrait,
    tenant: Uuid,
    person: Uuid,
    token_space: Option<Uuid>,
) -> Result<Vec<mute::Model>, DbErr> {
    let mut query = mute::Entity::find()
        .filter(mute::Column::TenantId.eq(tenant))
        .filter(mute::Column::PersonId.eq(person))
        .order_by_desc(mute::Column::CreatedAt)
        .order_by_desc(mute::Column::Id);
    if let Some(space_id) = token_space {
        query = query.filter(mute::Column::SpaceId.eq(space_id));
    }
    let rows = query.all(tx).await?;
    if rows.is_empty() {
        return Ok(rows);
    }
    let mut scopes = HashSet::new();
    scopes.insert((ScopeKind::Tenant, tenant));
    for row in &rows {
        if let Some(space_id) = row.space_id {
            scopes.insert((ScopeKind::Space, space_id));
        }
        if let Some(record_id) = row.agent_id.or(row.goal_id) {
            scopes.insert((ScopeKind::Record, record_id));
        }
    }
    let scope_list: Vec<_> = scopes
        .into_iter()
        .map(|(kind, id)| ErasureScope { kind, id })
        .collect();
    let mut hidden = HashSet::new();
    for chunk in scope_list.chunks(TOMBSTONE_BATCH) {
        let found = covering_tombstones(tx, chunk)
            .await
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        hidden.extend(
            found
                .into_iter()
                .filter(|row| row.cause != ErasureCause::Removal)
                .map(|row| (row.scope.kind, row.scope.id)),
        );
    }
    Ok(rows
        .into_iter()
        .filter(|row| {
            !hidden.contains(&(ScopeKind::Tenant, tenant))
                && row
                    .space_id
                    .is_none_or(|space_id| !hidden.contains(&(ScopeKind::Space, space_id)))
                && row
                    .agent_id
                    .or(row.goal_id)
                    .is_none_or(|record_id| !hidden.contains(&(ScopeKind::Record, record_id)))
        })
        .collect())
}

/// Counts non-tombstoned mutes applying to all spaces or one space.
pub(super) async fn count_active_mutes(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    mutes: &ActiveMutes,
    space_id: Option<Uuid>,
) -> Result<(usize, usize), DbErr> {
    let Some(space_id) = space_id else {
        return Ok((mutes.agents.len(), mutes.goals.len()));
    };
    let goals = mutes
        .goal_spaces
        .values()
        .filter(|&&space| space == space_id)
        .count();
    let agents = if mutes.agents.is_empty() {
        0
    } else {
        member::Entity::find()
            .select_only()
            .column(member::Column::AgentId)
            .filter(member::Column::TenantId.eq(tenant))
            .filter(member::Column::SpaceId.eq(space_id))
            .filter(member::Column::AgentId.is_in(mutes.agents.iter().copied()))
            .distinct()
            .into_tuple::<Option<Uuid>>()
            .all(tx)
            .await?
            .len()
    };
    Ok((agents, goals))
}

async fn lock_person_mutes(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    person: Uuid,
) -> Result<(), DbErr> {
    if tx.get_database_backend() == DbBackend::Postgres {
        let hash = sha256_hex(&format!("{tenant}/{person}"));
        let key = u32::from_str_radix(&hash[..8], 16)
            .map(|key| i32::from_be_bytes(key.to_be_bytes()))
            .map_err(|error| DbErr::Custom(error.to_string()))?;
        tx.execute(
            Query::select().expr(
                Func::cust(Alias::new("pg_advisory_xact_lock"))
                    .arg(MUTE_LOCK_CLASS)
                    .arg(key),
            ),
        )
        .await?;
    }
    Ok(())
}

async fn verify_mute_target(
    write: &mut Write<'_>,
    caller: &Caller,
    (tenant, person, account): (Uuid, Uuid, Uuid),
    target: TargetInput,
) -> Result<(Option<Uuid>, Vec<ErasureScope>), FeedError> {
    match target {
        TargetInput::Agent(agent_id) => {
            verify_agent_target(
                write.transaction(),
                write.state(),
                caller,
                (tenant, person),
                agent_id,
            )
            .await?;
            let scopes = vec![
                ErasureScope {
                    kind: ScopeKind::Account,
                    id: account,
                },
                ErasureScope {
                    kind: ScopeKind::Tenant,
                    id: tenant,
                },
                ErasureScope {
                    kind: ScopeKind::Record,
                    id: agent_id,
                },
            ];
            Ok((None, scopes))
        }
        TargetInput::Goal(goal_id) => {
            let space_id = verify_goal_target(write, caller, tenant, goal_id).await?;
            let scopes = vec![
                ErasureScope {
                    kind: ScopeKind::Account,
                    id: account,
                },
                ErasureScope {
                    kind: ScopeKind::Tenant,
                    id: tenant,
                },
                ErasureScope {
                    kind: ScopeKind::Space,
                    id: space_id,
                },
                ErasureScope {
                    kind: ScopeKind::Record,
                    id: goal_id,
                },
            ];
            Ok((Some(space_id), scopes))
        }
    }
}

async fn verify_agent_target(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    (tenant, person): (Uuid, Uuid),
    agent_id: Uuid,
) -> Result<(), FeedError> {
    let space_ids: Vec<Uuid> = space::Entity::find()
        .select_only()
        .column(space::Column::Id)
        .filter(space::Column::TenantId.eq(tenant))
        .filter(space::Column::Id.in_subquery(reader_spaces_within(person, caller.token_space())))
        .filter(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Tenant,
            Expr::val(tenant),
        )))
        .filter(Expr::not_exists(non_removal_tombstones(
            ScopeKind::Space,
            col(space::Column::Id),
        )))
        .into_tuple()
        .all(tx)
        .await?;
    if space_ids.is_empty() {
        return Err(FeedError::NotFound);
    }
    let space_strings: Vec<String> = space_ids.iter().map(Uuid::to_string).collect();
    let calls: Vec<_> = space_strings
        .iter()
        .map(|space_id| {
            CallContext::builder()
                .caller(caller)
                .operation(CallOperation::Read("get_space"))
                .target(CallTarget::Space(space_id))
                .build()
        })
        .collect();
    let decisions = state.allow_caller_policy_batch(tx, &calls).await?;
    let readable_spaces: Vec<Uuid> = space_ids
        .into_iter()
        .zip(decisions)
        .filter_map(|(id, decision)| matches!(decision, Allowance::Allowed).then_some(id))
        .collect();
    let mut readable = false;
    for chunk in readable_spaces.chunks(SPACE_MEMBER_BATCH) {
        if member::Entity::find()
            .filter(member::Column::TenantId.eq(tenant))
            .filter(member::Column::AgentId.eq(agent_id))
            .filter(member::Column::SpaceId.is_in(chunk.iter().copied()))
            .one(tx)
            .await?
            .is_some()
        {
            readable = true;
            break;
        }
    }
    if !readable {
        return Err(FeedError::NotFound);
    }
    Ok(())
}

async fn verify_goal_target(
    write: &mut Write<'_>,
    caller: &Caller,
    tenant: Uuid,
    goal_id: Uuid,
) -> Result<Uuid, FeedError> {
    let Some(goal) = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&goal_id.to_string())
        .await?
        .filter(|row| row.tenant_id == tenant)
    else {
        return Err(FeedError::NotFound);
    };
    let space_id = goal.space_id;
    let checked = check_space(
        OperationAccess::Write(write),
        caller,
        &space_id.to_string(),
        READ_ROLES,
    )
    .await;
    match checked {
        Ok(_) => {}
        Err(SpaceAccessError::NotFound) => return Err(FeedError::NotFound),
        Err(error) => return Err(error.into()),
    }
    let allowed = read_operation_allowed(
        write.transaction(),
        write.state(),
        caller,
        CallTarget::Object(TargetKind::Goal, &goal_id.to_string()),
        "get_goal",
    )
    .await?;
    if !allowed {
        return Err(FeedError::NotFound);
    }
    Ok(space_id)
}

async fn find_existing_mute(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    person: Uuid,
    target: TargetInput,
) -> Result<Option<mute::Model>, DbErr> {
    let query = mute::Entity::find()
        .filter(mute::Column::TenantId.eq(tenant))
        .filter(mute::Column::PersonId.eq(person));
    let query = match target {
        TargetInput::Agent(id) => query.filter(mute::Column::AgentId.eq(id)),
        TargetInput::Goal(id) => query.filter(mute::Column::GoalId.eq(id)),
    };
    query.one(tx).await
}

async fn insert_mute(
    write: &mut Write<'_>,
    (tenant, person, account): (Uuid, Uuid, Uuid),
    target: TargetInput,
    space_id: Option<Uuid>,
) -> Result<mute::Model, FeedError> {
    let (agent_id, goal_id) = match target {
        TargetInput::Agent(id) => (Some(id), None),
        TargetInput::Goal(id) => (None, Some(id)),
    };
    let now = stored_time(write.now_millis()?)?;
    let model = mute::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(tenant),
        person_id: Set(person),
        account_id: Set(account),
        agent_id: Set(agent_id),
        goal_id: Set(goal_id),
        space_id: Set(space_id),
        created_at: Set(now),
    }
    .insert(write.transaction())
    .await?;
    Ok(model)
}

fn mute_scopes(account: Uuid, row: &mute::Model) -> Vec<ErasureScope> {
    let mut scopes = vec![
        ErasureScope {
            kind: ScopeKind::Account,
            id: account,
        },
        ErasureScope {
            kind: ScopeKind::Tenant,
            id: row.tenant_id,
        },
    ];
    if let Some(space_id) = row.space_id {
        scopes.push(ErasureScope {
            kind: ScopeKind::Space,
            id: space_id,
        });
    }
    if let Some(record_id) = row.agent_id.or(row.goal_id) {
        scopes.push(ErasureScope {
            kind: ScopeKind::Record,
            id: record_id,
        });
    }
    scopes
}

fn mute_from_model(row: mute::Model) -> FeedMute {
    let target = if let Some(id) = row.agent_id {
        MuteTarget::Agent { id }
    } else {
        MuteTarget::Goal {
            id: row.goal_id.unwrap_or_default(),
            space: row.space_id.unwrap_or_default(),
        }
    };
    FeedMute {
        id: row.id,
        target,
        created_at: wire_time(row.created_at.with_timezone(&Utc)),
    }
}

fn validate_mute_limit(
    limit: Option<usize>,
    (default, largest): (u16, u16),
) -> Result<usize, FeedError> {
    let limit = limit.unwrap_or(default.into());
    if !(1..=largest.into()).contains(&limit) {
        return Err(FeedError::Invalid(
            "limit",
            message!(
                messages,
                "core-validation-failed-mute-limit",
                largest = lorebay_messages::Value::Count(largest.into())
            ),
        ));
    }
    Ok(limit)
}

fn decode_mute_cursor(
    binding: &lorebay_types::CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<(SystemTime, Uuid)>, FeedError> {
    let invalid = FeedError::Invalid(
        "cursor",
        message!(messages, "core-validation-failed-mute-cursor"),
    );
    let Some(position) = decode_keyset(binding, cursor, invalid)? else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Time(at) => Ok(Some((at, position.id))),
        _ => Err(FeedError::Invalid(
            "cursor",
            message!(messages, "core-validation-failed-mute-cursor"),
        )),
    }
}

fn waiting_error(error: crate::PersonRequestError) -> FeedError {
    match error {
        crate::PersonRequestError::Caller(error) => error.into(),
        crate::PersonRequestError::Database(error) => error.into(),
        other => anyhow::Error::from(other).into(),
    }
}
