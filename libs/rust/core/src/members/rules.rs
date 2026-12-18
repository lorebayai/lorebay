use lorebay_storage::PurgeClass;
use lorebay_types::{CursorBinding, SortKey, now_millis, sha256_hex};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::pagination::{cursor_binding, decode_keyset, encode_keyset};
use crate::domain::request_routing::{pass_ineligible_requests, preview_passing_requests};
use crate::domain::stored::{require_stored_id, stored_time};
use crate::domain::{
    PersonalContextScope, delete_revision_private_rows, erase_personal_context,
    has_revision_private_rows, role_in_space, tenant_space,
};
use crate::entity::{member, space_person};
use crate::operation::object_refs;
use crate::repository::{
    GroupedPersonRecord, GroupedRosterAfter, GroupedRosterQuery, MemberRepository,
    PersonRepository, PersonalContextRepository, SpaceRepository,
};
use crate::{
    CallTarget, Caller, CallerError, LibraryState, PageOptions, PageSizeError, SpaceAccessError,
    SpaceReference, SpaceRole, TaskKeyword, Write, WriteOperation, end_sponsored_agent_work,
    lock_tenant_for_write, person_name_search_key, require_live_tenant, resolve_space,
};

/// Whether a member removal has been confirmed after its preview.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RemovalConfirmation {
    Confirmed,
    Preview,
}

/// The current effects of removing one person from a space.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct MemberRemovalPreview {
    pub person_name: String,
    pub space_name: String,
    pub agents: Vec<AgentRemovalPreview>,
    pub requests: Vec<PassingRequestsPreview>,
}

/// Work affected when a sponsored agent leaves.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentRemovalPreview {
    pub agent_id: String,
    pub agent_name: String,
    pub tasks_canceled: u64,
    pub planned_tasks_returned: u64,
    pub requests_withdrawn: u64,
}

/// Open requests passing to one remaining person.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PassingRequestsPreview {
    pub recipient: PreviewPerson,
    pub count: u64,
}

/// The person receiving open requests in a removal preview.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PreviewPerson {
    pub id: String,
    pub username: String,
    pub name: String,
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum SpaceMemberError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("Confirm this member removal.")]
    ConfirmPreview(MemberRemovalPreview),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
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
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceMemberKind {
    Agent,
    Person,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberFilters {
    pub role: Option<SpaceRole>,
    pub kind: Option<SpaceMemberKind>,
    pub q: Option<TaskKeyword>,
    pub former: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberFormer {
    pub joined_at: i64,
    pub left_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberPerson {
    pub id: String,
    pub username: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberAgentIdentity {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SpaceMemberAgentState {
    Active,
    Pending,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberAgent {
    pub kind: &'static str,
    pub agent: SpaceMemberAgentIdentity,
    pub role: SpaceRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<SpaceMemberAgentState>,
    pub joined_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub former: Option<SpaceMemberFormer>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMemberGroup {
    pub kind: &'static str,
    pub person: SpaceMemberPerson,
    pub role: SpaceRole,
    pub joined_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub former: Option<SpaceMemberFormer>,
    pub agents: Vec<SpaceMemberAgent>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceMembersPage {
    pub items: Vec<SpaceMemberGroup>,
    pub counts: super::SpaceMemberCounts,
    pub next_cursor: Option<String>,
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
    filters: SpaceMemberFilters,
) -> Result<SpaceMembersPage, SpaceMemberError> {
    options.validate()?;
    state
        .run_read(
            caller,
            "list_members",
            CallTarget::Space(slug),
            async |handle| {
                let authorized =
                    check_space(handle.transaction(), caller, slug, READ_ROLES).await?;
                list_space_members_page(
                    handle.transaction(),
                    caller,
                    &authorized.space.id,
                    &options,
                    &filters,
                )
                .await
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
    // Removal locks the person before changing member rows, so locking the person first avoids deadlock.
    let target = lock_member_person(write.transaction(), caller, person).await?;
    let (authorized, _) = check_locked_space(write.transaction(), caller, slug).await?;
    check_space_member_add_role(authorized.role, role)?;
    let account = target.ok_or(SpaceMemberError::UserNotFound)?;
    let username = account.username.as_str();
    let person_id = account.id;
    let existing = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .any_by_space_and_account(&authorized.space.id, &person_id.to_string())
        .await?;
    if let Some(existing) = existing.as_ref().filter(|row| row.state == "active") {
        write.finish_without_record();
        return existing_member(username, account.name, existing)
            .map(|addition| (addition, person_id));
    }
    let space_id = require_stored_id(&authorized.space.id)?;
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    save_person_member(
        write.transaction(),
        existing,
        (tenant_id, space_id, person_id),
        role,
    )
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
    let (target, _, _) =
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
    Ok(person_member(&account.username, account.name, role))
}

pub async fn remove_space_member(
    state: &LibraryState,
    caller: &Caller,
    slug: &str,
    username: &str,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    state
        .run_write(async |write| {
            remove_space_member_in(write, caller, slug, (username, None), confirmation).await
        })
        .await
}

pub async fn remove_space_member_in(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RemoveMember,
            CallTarget::Space(slug),
        )
        .await??;
    caller.person()?;
    let (target, account, space_name) =
        mutation_target(write.transaction(), caller, slug, person, None).await?;
    let removing_lead = (target.account_id.to_string() != caller.person_id)
        .then(|| require_stored_id(&caller.person_id))
        .transpose()?;
    if confirmation == RemovalConfirmation::Preview {
        return Err(SpaceMemberError::ConfirmPreview(
            removal_preview(
                write.transaction(),
                caller,
                &target,
                (account.name, space_name),
                removing_lead,
            )
            .await?,
        ));
    }
    apply_member_removal(write, caller, target, removing_lead).await
}

async fn apply_member_removal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: member::Model,
    removing_lead: Option<Uuid>,
) -> Result<(), SpaceMemberError> {
    let affected_space = target.space_id;
    let changed_person = target.account_id;
    let refs = object_refs("person", target.account_id, Some(target.space_id));
    retire_removed_member(write, &target).await?;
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

async fn retire_removed_member(
    write: &mut Write<'_>,
    target: &member::Model,
) -> Result<(), SpaceMemberError> {
    let keys = (target.tenant_id, target.space_id, target.account_id);
    let retired_revision = target.context_revision;
    let registry = match retired_revision {
        Some(rev) if has_revision_private_rows(write.transaction(), keys, rev).await? => {
            Some((rev, write.personal_context_erasure()?.registry().clone()))
        }
        _ => None,
    };
    let member_repo = MemberRepository::builder()
        .connection(write.transaction())
        .build();
    member_repo
        .remove_person(target.id, now_millis().map_err(anyhow::Error::from)?)
        .await?;
    member_repo
        .rotate_context_revision(keys.0, target.id, Uuid::now_v7())
        .await?;
    if let Some((rev, registry)) = registry {
        delete_revision_private_rows(write.transaction(), keys, rev).await?;
        let record = erase_personal_context(
            write.transaction(),
            &registry,
            &[PersonalContextScope::Revision {
                id: rev,
                tenant_id: keys.0,
                space_id: keys.1,
                person_id: keys.2,
            }],
            PurgeClass::Hour,
        )
        .await
        .map_err(anyhow::Error::from)?;
        write.record_erasure(record);
    }
    Ok(())
}

const READ_ROLES: &[SpaceRole] = &[
    SpaceRole::Owner,
    SpaceRole::Admin,
    SpaceRole::Contributor,
    SpaceRole::Viewer,
];
const MANAGE_ROLES: &[SpaceRole] = &[SpaceRole::Owner, SpaceRole::Admin];

async fn save_person_member(
    transaction: &DatabaseTransaction,
    existing: Option<member::Model>,
    (tenant, space, person): (Uuid, Uuid, Uuid),
    role: SpaceRole,
) -> Result<(), SpaceMemberError> {
    let now = stored_time(now_millis().map_err(anyhow::Error::from)?)?;
    let repository = MemberRepository::builder().connection(transaction).build();
    if let Some(existing) = existing {
        let mut model = existing.into_active_model();
        model.state = Set("active".to_owned());
        model.role = Set(role.as_str().to_owned());
        model.created_at = Set(now);
        model.updated_at = Set(now);
        model.removed_at = Set(None);
        model.context_revision = Set(Some(Uuid::now_v7()));
        repository.update(model).await?;
    } else {
        repository
            .insert(member::ActiveModel {
                agent_id: Set(None),
                agent_name: Set(None),
                state: Set("active".to_owned()),
                id: Set(Uuid::now_v7()),
                tenant_id: Set(tenant),
                space_id: Set(space),
                account_id: Set(person),
                role: Set(role.as_str().to_owned()),
                context_revision: Set(Some(Uuid::now_v7())),
                created_at: Set(now),
                updated_at: Set(now),
                ..Default::default()
            })
            .await?;
    }
    Ok(())
}

async fn list_space_members_page(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space_id: &str,
    options: &PageOptions,
    filters: &SpaceMemberFilters,
) -> Result<SpaceMembersPage, SpaceMemberError> {
    let stored_space_id = require_stored_id(space_id)?;
    let scope = serde_json::to_string(&(
        space_id,
        filters.role,
        filters.kind,
        filters.q.as_ref().map(TaskKeyword::as_str),
        filters.former,
    ))
    .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("members:{}", sha256_hex(&scope)), 3, caller);
    let after = roster_after(&binding, options)?;
    let repository = MemberRepository::builder().connection(transaction).build();
    let mut records = repository
        .list_grouped_people(GroupedRosterQuery {
            tenant: &caller.tenant_id,
            space_id,
            filters,
            after: after.as_ref(),
            limit: options.page_size + 1,
        })
        .await?;
    let has_more = records.len() as u64 > options.page_size;
    records.truncate(options.page_size as usize);
    let next_cursor = records
        .last()
        .filter(|_| has_more)
        .map(|record| encode_keyset(&binding, SortKey::Text(record.name.clone()), record.id));
    let people: Vec<_> = records.iter().map(|record| record.id).collect();
    let agents = if people.is_empty() || filters.kind == Some(SpaceMemberKind::Person) {
        Vec::new()
    } else {
        repository
            .agents_for_people(space_id, &people, filters.former)
            .await?
    };
    let items = records
        .into_iter()
        .map(|record| member_group(record, &agents, filters))
        .collect::<Result<Vec<_>, _>>()?;
    let counts = repository
        .space_member_counts(&caller.tenant_id, &[stored_space_id])
        .await?
        .remove(&stored_space_id)
        .unwrap_or_default();
    Ok(SpaceMembersPage {
        items,
        counts,
        next_cursor,
    })
}

fn member_group(
    record: GroupedPersonRecord,
    agents: &[member::Model],
    filters: &SpaceMemberFilters,
) -> Result<SpaceMemberGroup, DbErr> {
    let person_matches = filters.kind.is_none()
        && filters.q.as_ref().is_none_or(|q| {
            let name = person_name_search_key(&record.name);
            person_name_search_key(q.as_str())
                .split_whitespace()
                .all(|word| name.contains(word))
        });
    let nested = agents
        .iter()
        .filter(|agent| agent.account_id == record.id)
        .filter(|_| filters.kind != Some(SpaceMemberKind::Person))
        .filter(|agent| filters.role.is_none_or(|role| agent.role == role.as_str()))
        .filter(|agent| {
            person_matches
                || filters.q.as_ref().is_none_or(|q| {
                    let name = agent
                        .agent_name
                        .as_deref()
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    q.as_str()
                        .to_ascii_lowercase()
                        .split_whitespace()
                        .all(|word| name.contains(word))
                })
        })
        .map(member_agent)
        .collect::<Result<Vec<_>, _>>()?;
    let joined_at = record.created_at.timestamp_millis();
    Ok(SpaceMemberGroup {
        kind: "person",
        person: SpaceMemberPerson {
            id: record.id.to_string(),
            username: record.username,
            name: record.name,
        },
        role: SpaceRole::try_from(record.role.as_str())
            .map_err(|error| DbErr::Type(error.to_string()))?,
        joined_at,
        former: (record.state == "removed")
            .then(|| {
                record.removed_at.map(|at| SpaceMemberFormer {
                    joined_at,
                    left_at: at.timestamp_millis(),
                })
            })
            .flatten(),
        agents: nested,
    })
}

fn member_agent(record: &member::Model) -> Result<SpaceMemberAgent, DbErr> {
    let joined_at = record.admitted_at.map(|at| at.timestamp_millis());
    let former = if record.state == "removed" {
        joined_at
            .zip(record.removed_at)
            .map(|(joined_at, at)| SpaceMemberFormer {
                joined_at,
                left_at: at.timestamp_millis(),
            })
    } else {
        None
    };
    Ok(SpaceMemberAgent {
        kind: "agent",
        agent: SpaceMemberAgentIdentity {
            id: record
                .agent_id
                .ok_or_else(|| DbErr::Type("Missing agent ID".into()))?
                .to_string(),
            name: record.agent_name.clone().unwrap_or_default(),
        },
        role: SpaceRole::try_from(record.role.as_str())
            .map_err(|error| DbErr::Type(error.to_string()))?,
        state: match record.state.as_str() {
            "active" => Some(SpaceMemberAgentState::Active),
            "pending" => Some(SpaceMemberAgentState::Pending),
            _ => None,
        },
        joined_at,
        former,
    })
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
) -> Result<Option<GroupedRosterAfter>, SpaceMemberError> {
    decode_keyset(
        binding,
        options.cursor.as_deref(),
        SpaceMemberError::InvalidCursor,
    )?
    .map(|position| match position.sort_key {
        SortKey::Text(name) => Ok(GroupedRosterAfter {
            name,
            id: position.id,
        }),
        _ => Err(SpaceMemberError::InvalidCursor),
    })
    .transpose()
}

async fn mutation_target(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    slug: &str,
    person: (&str, Option<Uuid>),
    role: Option<SpaceRole>,
) -> Result<(member::Model, space_person::Model, String), SpaceMemberError> {
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let target_person = lock_member_person(transaction, caller, person).await?;
    if role.is_none()
        && let Some(account) = &target_person
        && let Ok((space, _)) = tenant_space(transaction, caller, slug).await
    {
        lock_departing_personal_context(transaction, space.tenant_id, space.id, account.id).await?;
    }
    let (authorized, space_name) = check_locked_space(transaction, caller, slug).await?;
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
    Ok((target, account, space_name))
}

async fn lock_departing_personal_context(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    space_id: Uuid,
    person_id: Uuid,
) -> Result<(), DbErr> {
    // Match Personal context lock order (`tenant -> person -> member -> doc -> proposal -> space`) before locking other space members.
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_personal_context_members(tenant_id, space_id, person_id, None)
        .await?;
    let context_repo = PersonalContextRepository::builder()
        .connection(transaction)
        .build();
    context_repo
        .lock_doc_by_person(tenant_id, space_id, person_id)
        .await?;
    context_repo
        .lock_proposals_for_person(tenant_id, space_id, person_id)
        .await?;
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .share_by_id(tenant_id, space_id)
        .await?;
    Ok(())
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
) -> Result<(AuthorizedSpace, String), SpaceAccessError> {
    let (space, _) = tenant_space(transaction, caller, slug).await?;
    let name = space.name;
    let space = SpaceReference {
        id: space.id.to_string(),
    };
    MemberRepository::builder()
        .connection(transaction)
        .build()
        .lock_space(&space.id)
        .await?;
    Ok((
        check_role(transaction, caller, space, MANAGE_ROLES).await?,
        name,
    ))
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

async fn removal_preview(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: &member::Model,
    names: (String, String),
    removing_lead: Option<Uuid>,
) -> Result<MemberRemovalPreview, SpaceMemberError> {
    let (agents, withdrawn) = crate::preview_sponsored_agent_departures(
        transaction,
        &caller.tenant_id,
        &target.account_id.to_string(),
        target.space_id,
    )
    .await
    .map_err(anyhow::Error::from)?;
    let requests = preview_passing_requests(
        transaction,
        &caller.tenant_id,
        target.space_id,
        (target.account_id, removing_lead),
        &withdrawn,
    )
    .await?;
    Ok(MemberRemovalPreview {
        person_name: names.0,
        space_name: names.1,
        agents,
        requests,
    })
}
