use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use lorebay_messages::message;
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::rules::{
    READ_ROLES, RemovalPreviewPlan, Remover, apply_member_removal, check_role, lock_member_person,
    removal_preview_with_targets,
};
use super::{SpaceMemberError, parse_role};
use crate::domain::key::KeyKind;
use crate::domain::key::parse_key;
use crate::domain::space_state::space_hold_at;
use crate::domain::tenant_space;
use crate::entity::{member, space_goal, space_person};
use crate::messages;
use crate::repository::{GoalRepository, MemberRepository, PersonRepository};
use crate::{
    AgentMembershipEffect, CallTarget, Caller, LibraryState, RemovalConfirmation, SpaceAccessError,
    SpaceEntry, SpaceReference, Write, WriteOperation, lock_tenant_for_write, open_space,
};

/// Optional recipients for a leaving person's goals and open requests.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct LeaveRecipients {
    #[builder(default = BTreeMap::new())]
    #[serde(default)]
    pub goals: BTreeMap<String, String>,
    #[builder(default = None)]
    #[serde(default)]
    pub requests: Option<String>,
}

/// Resolved goal and recipient IDs for leaving a space.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct ResolvedRecipients {
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub goals: BTreeMap<Uuid, Uuid>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requests: Option<Uuid>,
}

impl ResolvedRecipients {
    pub fn id_list(&self) -> Vec<Uuid> {
        let mut ids =
            Vec::with_capacity(self.goals.len() * 2 + usize::from(self.requests.is_some()));
        for (goal, person) in &self.goals {
            ids.push(*goal);
            ids.push(*person);
        }
        ids.extend(self.requests);
        ids
    }

    pub fn goal_strings(&self) -> BTreeMap<String, String> {
        self.goals
            .iter()
            .map(|(goal, person)| (goal.to_string(), person.to_string()))
            .collect()
    }
}

/// Resolves an active member's space and leave recipients by ID for keyed self-departure replays.
/// Returns `Ok((space_id, None))` for a departed member without consulting the roster or goals.
pub async fn resolve_leave_call(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    recipients: &LeaveRecipients,
) -> Result<(Uuid, Option<ResolvedRecipients>), SpaceMemberError> {
    caller.person()?;
    state
        .run_read(
            caller,
            WriteOperation::LeaveSpace,
            CallTarget::Space(space),
            async |handle| {
                let tx = handle.transaction();
                let (found, _) = tenant_space(tx, caller, space).await?;
                let row = MemberRepository::builder()
                    .connection(tx)
                    .build()
                    .any_by_space_and_account(&found.id.to_string(), caller.person_id())
                    .await?;
                let Some(member) = row else {
                    return Err(SpaceAccessError::NotFound.into());
                };
                if member.state == "active" {
                    let resolved =
                        resolve_leave_recipients(tx, caller, &member, recipients).await?;
                    return Ok((found.id, Some(resolved)));
                }
                if member.state == "removed" && member.removed_cause.is_none() {
                    return Ok((found.id, None));
                }
                Err(SpaceAccessError::NotFound.into())
            },
        )
        .await
}

/// Resolves a departed caller's leave arguments strictly against the IDs bound in their own
/// receipt, in one read transaction. Returns `Ok(None)` for any reference that does not match.
pub async fn resolve_departed_leave_targets(
    state: &LibraryState,
    caller: &Caller,
    space_id: Uuid,
    recipients: &LeaveRecipients,
    recorded_ids: &[Uuid],
) -> Result<Option<ResolvedRecipients>, SpaceMemberError> {
    let bound = recorded_ids.get(1..).unwrap_or_default();
    let needs_goals = recipients
        .goals
        .keys()
        .any(|key| matches!(Reference::parse(key), Reference::Name(_)));
    let needs_people = recipients
        .requests
        .as_deref()
        .into_iter()
        .chain(recipients.goals.values().map(String::as_str))
        .any(|person| matches!(Reference::parse(person.trim()), Reference::Name(_)));
    state
        .run_server_read(async |handle| {
            let tx = handle.transaction();
            let goal_rows = if needs_goals && !bound.is_empty() {
                GoalRepository::builder()
                    .connection(tx)
                    .build()
                    .by_ids(bound)
                    .await?
                    .into_iter()
                    .filter(|goal| goal.space_id == space_id)
                    .collect()
            } else {
                Vec::new()
            };
            let people_rows = if needs_people && !bound.is_empty() {
                let id_strings: Vec<String> = bound.iter().map(Uuid::to_string).collect();
                PersonRepository::builder()
                    .connection(tx)
                    .build()
                    .by_ids(&caller.tenant_id, &id_strings)
                    .await?
            } else {
                Vec::new()
            };
            Ok(match_departed_recipients(
                recipients,
                bound,
                &goal_rows,
                &people_rows,
            ))
        })
        .await
}

fn match_departed_recipients(
    recipients: &LeaveRecipients,
    bound: &[Uuid],
    goal_rows: &[space_goal::Model],
    people_rows: &[space_person::Model],
) -> Option<ResolvedRecipients> {
    let match_person = |raw: &str| -> Option<Uuid> {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.contains('\0') {
            return None;
        }
        match Reference::parse(trimmed) {
            Reference::Id(id) => bound.contains(&id).then_some(id),
            Reference::Name(name) if is_id_shaped(name) => None,
            Reference::Name(name) => people_rows
                .iter()
                .find(|person| person.removed_at.is_none() && person.username == name)
                .map(|person| person.id),
        }
    };
    let requests = match &recipients.requests {
        None => None,
        Some(person) => Some(match_person(person)?),
    };
    let mut goals = BTreeMap::new();
    for (goal_ref, person_ref) in &recipients.goals {
        let goal_id = match Reference::parse(goal_ref) {
            Reference::Id(id) => bound.contains(&id).then_some(id)?,
            Reference::Name(name) if is_id_shaped(name) => return None,
            Reference::Name(name) => {
                let number = parse_key(KeyKind::Goal, name)?;
                goal_rows
                    .iter()
                    .find(|goal| goal.number == number)
                    .map(|goal| goal.id)?
            }
        };
        let person_id = match_person(person_ref)?;
        if let Some(existing) = goals.insert(goal_id, person_id)
            && existing != person_id
        {
            return None;
        }
    }
    Some(ResolvedRecipients { goals, requests })
}

/// Resolves a space by ID or slug in the caller's tenant for keyed self-departure replays.
pub async fn resolve_leave_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<String, SpaceMemberError> {
    caller.person()?;
    state
        .run_read(
            caller,
            WriteOperation::LeaveSpace,
            CallTarget::Space(space),
            async |handle| {
                let (found, _) = tenant_space(handle.transaction(), caller, space).await?;
                let row = MemberRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .any_by_space_and_account(&found.id.to_string(), caller.person_id())
                    .await?;
                let visible = row.is_some_and(|member| {
                    member.state == "active"
                        || (member.state == "removed" && member.removed_cause.is_none())
                });
                if !visible {
                    return Err(SpaceAccessError::NotFound.into());
                }
                Ok(found.id.to_string())
            },
        )
        .await
}

/// Leaves a space as the caller, previewing effects unless `confirmation` is confirmed.
pub async fn leave_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    recipients: &LeaveRecipients,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    state
        .run_retrying_write(async |write| {
            leave_space_in(write, caller, space, recipients, confirmation).await
        })
        .await
}

/// Leaves a space in the current write transaction.
pub async fn leave_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    recipients: &LeaveRecipients,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    caller.person()?;
    write
        .begin_operation(caller, WriteOperation::LeaveSpace, CallTarget::Space(space))
        .await??;
    leave_member(write, caller, space, recipients, confirmation).await
}

async fn leave_member(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    recipients: &LeaveRecipients,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    let (target, account, space_name) = lock_leave_target(write, caller, space).await?;
    let resolved =
        resolve_leave_recipients(write.transaction(), caller, &target, recipients).await?;
    finish_leave(
        write,
        caller,
        (target, account, space_name),
        resolved,
        confirmation,
    )
    .await
}

/// Locks the departing member and checks space access, holds, ownership, and resolved recipients.
pub(crate) async fn lock_and_validate_leave(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    resolved: &ResolvedRecipients,
) -> Result<(member::Model, space_person::Model, String), SpaceMemberError> {
    let target = lock_leave_target(write, caller, space).await?;
    validate_leave_recipients(write.transaction(), caller, &target.0, resolved).await?;
    Ok(target)
}

/// Applies departure for an already-locked and validated member target.
pub(crate) async fn apply_leave_member(
    write: &mut Write<'_>,
    caller: &Caller,
    target: member::Model,
    resolved: ResolvedRecipients,
) -> Result<(), SpaceMemberError> {
    let remover = Remover::Themself {
        operation: WriteOperation::LeaveSpace,
        goals: resolved.goals,
        requests: resolved.requests,
    };
    apply_member_removal(write, &caller.tenant_id, target, remover).await
}

async fn finish_leave(
    write: &mut Write<'_>,
    caller: &Caller,
    (target, account, space_name): (member::Model, space_person::Model, String),
    resolved: ResolvedRecipients,
    confirmation: RemovalConfirmation,
) -> Result<(), SpaceMemberError> {
    if confirmation == RemovalConfirmation::Preview {
        let preview = leave_preview(
            write,
            caller,
            &target,
            (account.name, space_name),
            &resolved,
        )
        .await?;
        return Err(SpaceMemberError::ConfirmLeavePreview(Box::new(preview)));
    }
    apply_leave_member(write, caller, target, resolved).await
}

pub(crate) async fn leave_preview(
    write: &Write<'_>,
    caller: &Caller,
    target: &member::Model,
    names: (String, String),
    resolved: &ResolvedRecipients,
) -> Result<super::MemberRemovalPreview, SpaceMemberError> {
    removal_preview_with_targets(
        write,
        caller,
        target,
        names,
        RemovalPreviewPlan {
            membership: AgentMembershipEffect::Remove,
            request_target: resolved.requests,
            goal_default: None,
            goal_targets: &resolved.goals,
        },
    )
    .await
}

async fn lock_leave_target(
    write: &Write<'_>,
    caller: &Caller,
    slug: &str,
) -> Result<(member::Model, space_person::Model, String), SpaceMemberError> {
    let transaction = write.transaction();
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let person = lock_member_person(
        transaction,
        caller,
        (caller.person_id(), caller_id(caller)?),
    )
    .await?;
    let (found, _) = tenant_space(transaction, caller, slug).await?;
    let space_name = found.name;
    let space_ref = SpaceReference {
        id: found.id.to_string(),
    };
    let members = MemberRepository::builder().connection(transaction).build();
    members.lock_space(&space_ref.id).await?;
    let authorized = check_role(write.handle(), caller, space_ref, READ_ROLES).await?;
    let account = person.ok_or(SpaceAccessError::NotFound)?;
    let target = members
        .by_space_and_account(&authorized.space.id, &account.id.to_string())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let space = open_space(write, target.space_id, SpaceEntry::Target(authorized.role)).await?;
    if let Some(hold) = space_hold_at(transaction, &space).await? {
        return Err(hold.refusal(&write.state().settings().catalogs).into());
    }
    super::keep_an_owner(transaction, &caller.tenant_id, &target, None).await?;
    Ok((target, account, space_name))
}

fn caller_id(caller: &Caller) -> Result<Option<Uuid>, SpaceMemberError> {
    Ok(Some(
        Uuid::parse_str(caller.person_id()).map_err(anyhow::Error::from)?,
    ))
}

pub(crate) async fn resolve_leave_recipients(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: &member::Model,
    recipients: &LeaveRecipients,
) -> Result<ResolvedRecipients, SpaceMemberError> {
    if recipients.goals.is_empty() && recipients.requests.is_none() {
        return Ok(ResolvedRecipients {
            goals: BTreeMap::new(),
            requests: None,
        });
    }
    let roster = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(&caller.tenant_id, &target.space_id.to_string())
        .await?;
    let eligible = eligible_recipients(transaction, &caller.tenant_id, &roster, target).await?;
    let requests = recipients
        .requests
        .as_deref()
        .map(|person| find_recipient(&eligible, person, "requests"))
        .transpose()?;
    let goals = resolve_goal_targets(transaction, target, &recipients.goals, &eligible).await?;
    Ok(ResolvedRecipients { goals, requests })
}

struct EligibleRecipient {
    id: Uuid,
    username: String,
}

async fn eligible_recipients(
    transaction: &DatabaseTransaction,
    tenant: &str,
    roster: &[member::Model],
    departing: &member::Model,
) -> Result<Vec<EligibleRecipient>, SpaceMemberError> {
    let mut ids = BTreeSet::new();
    for row in roster {
        if row.account_id == departing.account_id {
            continue;
        }
        if parse_role(&row.role)?.as_str() == "viewer" {
            continue;
        }
        ids.insert(row.account_id.to_string());
    }
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let id_list: Vec<String> = ids.into_iter().collect();
    let people = PersonRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &id_list)
        .await?;
    Ok(people
        .into_iter()
        .filter(|person| person.removed_at.is_none())
        .map(|person| EligibleRecipient {
            id: person.id,
            username: person.username,
        })
        .collect())
}

pub(crate) async fn validate_leave_recipients(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: &member::Model,
    resolved: &ResolvedRecipients,
) -> Result<(), SpaceMemberError> {
    if resolved.goals.is_empty() && resolved.requests.is_none() {
        return Ok(());
    }
    let roster = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(&caller.tenant_id, &target.space_id.to_string())
        .await?;
    let eligible = eligible_recipients(transaction, &caller.tenant_id, &roster, target).await?;
    if let Some(person_id) = resolved.requests
        && !eligible.iter().any(|person| person.id == person_id)
    {
        return Err(invalid_recipient("requests"));
    }
    if resolved.goals.is_empty() {
        return Ok(());
    }
    let goals = GoalRepository::builder()
        .connection(transaction)
        .build()
        .owned_in_spaces(&[target.space_id], from_ref(&target.account_id))
        .await?;
    for (goal_id, person_id) in &resolved.goals {
        if !goals.iter().any(|goal| goal.id == *goal_id) {
            return Err(SpaceMemberError::InvalidInput {
                field: "goals",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-member-goal"),
            });
        }
        if !eligible.iter().any(|person| person.id == *person_id) {
            return Err(invalid_recipient("goals"));
        }
    }
    Ok(())
}

fn find_recipient(
    eligible: &[EligibleRecipient],
    reference: &str,
    field: &'static str,
) -> Result<Uuid, SpaceMemberError> {
    let trimmed = reference.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(invalid_recipient(field));
    }
    let found = match Reference::parse(trimmed) {
        Reference::Id(id) => eligible.iter().find(|person| person.id == id),
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => eligible.iter().find(|person| person.username == name),
    };
    found
        .map(|person| person.id)
        .ok_or_else(|| invalid_recipient(field))
}

async fn resolve_goal_targets(
    transaction: &DatabaseTransaction,
    target: &member::Model,
    raw: &BTreeMap<String, String>,
    eligible: &[EligibleRecipient],
) -> Result<BTreeMap<Uuid, Uuid>, SpaceMemberError> {
    if raw.is_empty() {
        return Ok(BTreeMap::new());
    }
    let goals = GoalRepository::builder()
        .connection(transaction)
        .build()
        .owned_in_spaces(&[target.space_id], from_ref(&target.account_id))
        .await?;
    let mut resolved = BTreeMap::new();
    for (goal_ref, person_ref) in raw {
        let goal = find_goal(&goals, goal_ref)?;
        let recipient = find_recipient(eligible, person_ref, "goals")?;
        if let Some(existing) = resolved.insert(goal.id, recipient)
            && existing != recipient
        {
            return Err(SpaceMemberError::InvalidInput {
                field: "goals",
                code: "conflict",
                detail: message!(messages, "core-validation-failed-member-goal-conflict"),
            });
        }
    }
    Ok(resolved)
}

fn find_goal<'a>(
    goals: &'a [space_goal::Model],
    reference: &str,
) -> Result<&'a space_goal::Model, SpaceMemberError> {
    let invalid = || SpaceMemberError::InvalidInput {
        field: "goals",
        code: "invalid",
        detail: message!(messages, "core-validation-failed-member-goal"),
    };
    match Reference::parse(reference) {
        Reference::Id(id) => goals.iter().find(|goal| goal.id == id),
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => {
            let number = parse_key(KeyKind::Goal, name).ok_or_else(invalid)?;
            goals.iter().find(|goal| goal.number == number)
        }
    }
    .ok_or_else(invalid)
}

fn invalid_recipient(field: &'static str) -> SpaceMemberError {
    SpaceMemberError::InvalidInput {
        field,
        code: "invalid",
        detail: message!(messages, "core-validation-failed-member-recipient"),
    }
}
