use lorebay_types::{CursorBinding, SortKey, now_millis};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::request_routing::pass_ineligible_requests;
use crate::domain::role_in_space;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::tenant_space;
use crate::entity::{member, space_person};
use crate::operation::object_refs;
use crate::repository::{
    MemberRecord, MemberRepository, PersonRepository, RosterAfter, RosterQuery, SpaceRepository,
};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, Page, PageOptions, SpaceAccessError,
    SpaceReference, SpaceRole, Write, WriteOperation, end_sponsored_agent_work,
    lock_tenant_for_write, require_live_tenant, resolve_space,
};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceMemberError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("Make someone else Owner first.")]
    LastOwner,
    #[error("Space member not found")]
    NotFound,
    #[error("User not found")]
    UserNotFound,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMember {
    pub username: String,
    /// The person's display name, or the sponsor's for an agent.
    pub name: String,
    pub role: SpaceRole,
    pub agent_name: Option<String>,
    pub agent_id: Option<String>,
}

/// `added` is false when the person was already in the space; the call then changed nothing.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MemberAddition {
    pub member: SpaceMember,
    pub added: bool,
}

/// The kind of membership to include in a space roster.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SpaceMemberKind {
    Agent,
    Person,
}

impl SpaceMemberKind {
    fn roster_kind(self) -> RosterKind {
        match self {
            Self::Agent => RosterKind::Agent,
            Self::Person => RosterKind::Person,
        }
    }
}

pub async fn read_role(
    transaction: &DatabaseTransaction,
    person_id: &str,
    space_id: &str,
) -> Result<Option<SpaceRole>, SpaceAccessError> {
    let Some(space) = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .by_id(space_id)
        .await?
    else {
        return Ok(None);
    };
    require_live_tenant(transaction, &space.tenant_id.to_string()).await?;
    Ok(MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(space_id, person_id)
        .await?
        .map(|row| {
            SpaceRole::try_from(row.role.as_str()).map_err(|error| DbErr::Type(error.to_string()))
        })
        .transpose()?)
}

pub async fn list_space_members(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    options: PageOptions,
) -> Result<Page<SpaceMember>, SpaceMemberError> {
    list_space_members_by_kind(state, caller, slug, options, None).await
}

/// Lists space members, optionally restricted to one kind before pagination.
pub async fn list_space_members_by_kind(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    options: PageOptions,
    kind: Option<SpaceMemberKind>,
) -> Result<Page<SpaceMember>, SpaceMemberError> {
    let kind = kind.map(SpaceMemberKind::roster_kind);
    state
        .run_read(
            caller,
            "list_members",
            CallTarget::Space(slug),
            async |handle| {
                let transaction = handle.transaction();
                let authorized = check_space(transaction, caller, slug, READ_ROLES).await?;
                let list = match kind {
                    Some(kind) => format!("members_{}:{slug}", kind.as_str()),
                    None => format!("members:{slug}"),
                };
                let binding = cursor_binding(list, 2, caller);
                let after = roster_after(&binding, &options, kind)?;
                let mut records = MemberRepository::builder()
                    .connection(transaction)
                    .build()
                    .list(
                        RosterQuery::builder()
                            .tenant(caller.tenant_id.as_str())
                            .space_id(authorized.space.id.as_str())
                            .kind(kind.map(RosterKind::as_str))
                            .after(after.as_ref())
                            .limit(options.page_size + 1)
                            .build(),
                    )
                    .await?;
                let has_more = records.len() as u64 > options.page_size;
                records.truncate(options.page_size as usize);
                let next_cursor = records
                    .last()
                    .filter(|_| has_more)
                    .map(|record| roster_cursor(record, &binding))
                    .transpose()?;
                let items = records
                    .into_iter()
                    .map(space_member_from_record)
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Page::builder()
                    .items(items)
                    .next_cursor(next_cursor)
                    .build())
            },
        )
        .await
}

/// Only Owners may grant Owner; space leads may grant every other role.
pub fn check_space_member_add_role(
    caller_role: SpaceRole,
    role: SpaceRole,
) -> Result<(), SpaceAccessError> {
    match caller_role {
        SpaceRole::Owner => Ok(()),
        SpaceRole::Admin if role != SpaceRole::Owner => Ok(()),
        _ => Err(SpaceAccessError::PermissionRequired),
    }
}

pub async fn add_space_member(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
    role: SpaceRole,
) -> Result<MemberAddition, SpaceMemberError> {
    state
        .run_write(async |write| {
            add_space_member_in(write, caller, slug, (username, None), role)
                .await
                .map(|(addition, _)| addition)
        })
        .await
}

pub async fn add_space_member_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    role: SpaceRole,
) -> Result<(MemberAddition, Uuid), SpaceMemberError> {
    write
        .begin_operation(caller, WriteOperation::AddMember, CallTarget::Space(slug))
        .await??;
    caller.person()?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    // Removal locks the person before deleting member rows, so locking the person first avoids deadlock.
    let target = lock_member_person(write.transaction(), caller, person).await?;
    let authorized = check_locked_space(write.transaction(), caller, slug).await?;
    check_space_member_add_role(authorized.role, role)?;
    let account = target.ok_or(SpaceMemberError::UserNotFound)?;
    let username = account.username.as_str();
    let person_id = account.id;
    let existing = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_space_and_account(&authorized.space.id, &person_id.to_string())
        .await?;
    if let Some(existing) = existing {
        write.finish_without_record();
        return existing_member(username, account.name, &existing)
            .map(|addition| (addition, person_id));
    }
    let space_id = require_stored_id(&authorized.space.id)?;
    let id = Uuid::now_v7();
    let now = now_millis().map_err(anyhow::Error::from)?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(member::ActiveModel {
            agent_id: Set(None),
            agent_name: Set(None),
            state: Set("active".to_owned()),
            id: Set(id),
            space_id: Set(space_id),
            account_id: Set(person_id),
            role: Set(role.as_str().to_owned()),
            created_at: Set(stored_time(now)?),
            updated_at: Set(stored_time(now)?),
            ..Default::default()
        })
        .await?;
    write.record(
        WriteOperation::AddMember,
        &caller.tenant_id,
        vec![object_refs("person", person_id, Some(space_id))],
    );
    Ok((
        member_addition(username, account.name, role, true),
        person_id,
    ))
}

pub async fn change_space_member_role(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    state
        .run_write(async |write| {
            change_space_member_role_in(write, caller, slug, (username, None), role).await
        })
        .await
}

pub async fn change_space_member_role_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    role: SpaceRole,
) -> Result<SpaceMember, SpaceMemberError> {
    write
        .begin_operation(
            caller,
            WriteOperation::ChangeMember,
            CallTarget::Space(slug),
        )
        .await??;
    caller.person()?;
    let (target, name) =
        mutation_target(write.transaction(), caller, slug, person, Some(role)).await?;
    let affected_space = target.space_id;
    let changed_person = target.account_id;
    let refs = object_refs("person", target.account_id, Some(target.space_id));
    let mut model = target.into_active_model();
    model.role = Set(role.as_str().to_owned());
    model.updated_at = Set(stored_time(now_millis().map_err(anyhow::Error::from)?)?);
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    let effects = if role == SpaceRole::Viewer {
        end_sponsored_agent_work(
            write,
            &caller.tenant_id,
            &changed_person.to_string(),
            (Some(affected_space), crate::AgentMembershipEffect::Keep),
            "sponsor_role_changed",
        )
        .await?
    } else {
        crate::AgentDeparture::default()
    };
    pass_ineligible_requests(
        write,
        &caller.tenant_id,
        &[affected_space],
        changed_person,
        ("role_changed", None),
    )
    .await?;
    write.record(WriteOperation::ChangeMember, &caller.tenant_id, vec![refs]);
    write.record_departure(&effects)?;
    let account = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&caller.tenant_id, &changed_person.to_string())
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    Ok(person_member(&account.username, name, role))
}

pub async fn remove_space_member(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
) -> Result<(), SpaceMemberError> {
    state
        .run_write(async |write| {
            remove_space_member_in(write, caller, slug, (username, None)).await
        })
        .await
}

pub async fn remove_space_member_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
) -> Result<(), SpaceMemberError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RemoveMember,
            CallTarget::Space(slug),
        )
        .await??;
    caller.person()?;
    let (target, _) = mutation_target(write.transaction(), caller, slug, person, None).await?;
    let affected_space = target.space_id;
    let changed_person = target.account_id;
    let removing_lead = (target.account_id.to_string() != caller.person_id)
        .then(|| require_stored_id(&caller.person_id))
        .transpose()?;
    let refs = object_refs("person", target.account_id, Some(target.space_id));
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .delete(target.id)
        .await?;
    let effects = end_sponsored_agent_work(
        write,
        &caller.tenant_id,
        &changed_person.to_string(),
        (Some(affected_space), crate::AgentMembershipEffect::Remove),
        if removing_lead.is_none() {
            "sponsor_left"
        } else {
            "sponsor_removed"
        },
    )
    .await?;
    pass_ineligible_requests(
        write,
        &caller.tenant_id,
        &[affected_space],
        changed_person,
        (
            if removing_lead.is_some() {
                "member_removed"
            } else {
                "member_left"
            },
            removing_lead,
        ),
    )
    .await?;
    write.record_metadata(
        WriteOperation::RemoveMember,
        &caller.tenant_id,
        vec![refs],
        effects.removal_metadata(),
    );
    write.record_departure(&effects)?;
    Ok(())
}

const READ_ROLES: &[SpaceRole] = &[
    SpaceRole::Owner,
    SpaceRole::Admin,
    SpaceRole::Contributor,
    SpaceRole::Viewer,
];
const MANAGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

fn space_member_from_record(record: MemberRecord) -> Result<SpaceMember, DbErr> {
    let mut role = SpaceRole::try_from(record.role.as_str())
        .map_err(|error| DbErr::Type(error.to_string()))?;
    if matches!(
        RosterKind::try_from(record.kind.as_str())?,
        RosterKind::Agent
    ) {
        role = role.for_agent();
    }
    Ok(SpaceMember::builder()
        .username(record.username)
        .name(record.name)
        .role(role)
        .agent_name(record.agent_name)
        .agent_id(record.agent_id.map(|id| id.to_string()))
        .build())
}

fn existing_member(
    username: &str,
    name: String,
    existing: &member::Model,
) -> Result<MemberAddition, SpaceMemberError> {
    let role = SpaceRole::try_from(existing.role.as_str())
        .map_err(|error| DbErr::Type(error.to_string()))?;
    Ok(member_addition(username, name, role, false))
}

fn member_addition(username: &str, name: String, role: SpaceRole, added: bool) -> MemberAddition {
    MemberAddition::builder()
        .member(person_member(username, name, role))
        .added(added)
        .build()
}

fn person_member(username: &str, name: String, role: SpaceRole) -> SpaceMember {
    SpaceMember::builder()
        .username(username)
        .name(name)
        .role(role)
        .agent_name(None)
        .agent_id(None)
        .build()
}

fn roster_after(
    binding: &CursorBinding,
    options: &PageOptions,
    kind: Option<RosterKind>,
) -> Result<Option<RosterAfter>, SpaceMemberError> {
    let Some(position) = decode_keyset(
        binding,
        options.cursor.as_deref(),
        SpaceMemberError::InvalidCursor,
    )?
    else {
        return Ok(None);
    };
    let SortKey::Text(value) = position.sort_key else {
        return Err(SpaceMemberError::InvalidCursor);
    };
    let position: RosterPosition =
        serde_json::from_str(&value).map_err(|_| SpaceMemberError::InvalidCursor)?;
    if position.username.is_empty()
        || kind.is_some_and(|kind| position.kind != kind)
        || position.kind == RosterKind::Person && !position.agent_name.is_empty()
    {
        return Err(SpaceMemberError::InvalidCursor);
    }
    Ok(Some(RosterAfter::from(&position)))
}

fn roster_cursor(
    record: &MemberRecord,
    binding: &CursorBinding,
) -> Result<String, SpaceMemberError> {
    let position = RosterPosition::builder()
        .username(&record.username)
        .kind(RosterKind::try_from(record.kind.as_str())?)
        .agent_name(record.agent_name.as_deref().unwrap_or_default())
        .build();
    let value = serde_json::to_string(&position).map_err(anyhow::Error::from)?;
    Ok(encode_keyset(binding, SortKey::Text(value), Uuid::nil()))
}

async fn mutation_target(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    role: Option<SpaceRole>,
) -> Result<(member::Model, String), SpaceMemberError> {
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let target_person = lock_member_person(transaction, caller, person).await?;
    let authorized = check_locked_space(transaction, caller, slug).await?;
    let account = target_person.ok_or(SpaceMemberError::NotFound)?;
    let target = MemberRepository::builder()
        .connection(transaction)
        .build()
        .by_space_and_account(&authorized.space.id, &account.id.to_string())
        .await?
        .ok_or(SpaceMemberError::NotFound)?;
    let target_role = SpaceRole::try_from(target.role.as_str())
        .map_err(|error| DbErr::Type(error.to_string()))?;
    let owner_change = target_role == SpaceRole::Owner || role == Some(SpaceRole::Owner);
    if authorized.role != SpaceRole::Owner && owner_change {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if target_role == SpaceRole::Owner && role != Some(SpaceRole::Owner) {
        let owners = MemberRepository::builder()
            .connection(transaction)
            .build()
            .active_in_space(&caller.tenant_id, &authorized.space.id)
            .await?
            .into_iter()
            .filter(|member| member.role == "owner")
            .count();
        if owners <= 1 {
            return Err(SpaceMemberError::LastOwner);
        }
    }
    Ok((target, account.name))
}

struct AuthorizedSpace {
    space: SpaceReference,
    role: SpaceRole,
}

async fn check_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let space = resolve_space(transaction, caller, slug).await?;
    check_role(transaction, caller, space, allowed).await
}

async fn check_locked_space(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let (space, _) = tenant_space(transaction, caller, slug).await?;
    let space = SpaceReference {
        id: space.id.to_string(),
    };
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_space(&space.id)
        .await?;
    check_role(transaction, caller, space, MANAGE_ROLES).await
}

async fn check_role(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: SpaceReference,
    allowed: &[SpaceRole],
) -> Result<AuthorizedSpace, SpaceAccessError> {
    let role = role_in_space(transaction, caller, &space.id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    if !allowed.contains(&role) {
        return Err(SpaceAccessError::PermissionRequired);
    }
    Ok(AuthorizedSpace { space, role })
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum RosterKind {
    Agent,
    #[serde(rename = "human")]
    Person,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RosterPosition {
    username: String,
    kind: RosterKind,
    agent_name: String,
}

impl TryFrom<&str> for RosterKind {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "agent" => Ok(Self::Agent),
            "human" => Ok(Self::Person),
            _ => Err(DbErr::Type("Invalid space member kind".into())),
        }
    }
}

impl RosterKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Person => "human",
        }
    }
}

impl From<&RosterPosition> for RosterAfter {
    fn from(position: &RosterPosition) -> Self {
        Self::builder()
            .username(&position.username)
            .kind(position.kind.as_str())
            .agent_name(&position.agent_name)
            .build()
    }
}

/// Resolves an active person in the caller's tenant before a keyed write.
pub async fn resolve_tenant_person_id(
    state: &LibraryState,
    caller: &Caller,
    username: &str,
) -> Result<Uuid, SpaceMemberError> {
    state
        .run_read(caller, "get_space", CallTarget::None, async |handle| {
            PersonRepository::builder()
                .connection(handle.transaction())
                .build()
                .active_by_username(&caller.tenant_id, username)
                .await?
                .map(|person| person.id)
                .ok_or(SpaceMemberError::NotFound)
        })
        .await
}

/// Reads the current membership for a committed write's answer.
pub async fn read_space_member(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    person: &str,
) -> Result<SpaceMember, SpaceMemberError> {
    state
        .run_read(
            caller,
            "get_space",
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(handle.transaction(), caller, space, READ_ROLES).await?;
                let people = PersonRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let person = people
                    .by_id(&caller.tenant_id, person)
                    .await?
                    .ok_or(SpaceMemberError::NotFound)?;
                let member = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_space_and_account(&authorized.space.id, &person.id.to_string())
                    .await?
                    .ok_or(SpaceMemberError::NotFound)?;
                Ok(person_member(
                    &person.username,
                    person.name,
                    SpaceRole::try_from(member.role.as_str())
                        .map_err(|error| DbErr::Type(error.to_string()))?,
                ))
            },
        )
        .await
}

async fn lock_member_person(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (username, resolved): (&str, Option<Uuid>),
) -> Result<Option<space_person::Model>, DbErr> {
    let people = PersonRepository::builder().connection(transaction).build();
    if let Some(id) = resolved {
        people
            .lock_active_by_id(&caller.tenant_id, &id.to_string())
            .await
    } else {
        people
            .lock_active_by_username(&caller.tenant_id, username)
            .await
    }
}
