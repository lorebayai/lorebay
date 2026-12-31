use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use lorebay_messages::message;
use lorebay_types::{Reference, is_id_shaped};
use sea_orm::DatabaseTransaction;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::rules::{
    MemberPreviewKind, MemberWorkLock, READ_ROLES, RemovalPreviewPlan, Remover,
    apply_member_removal, check_role, lock_member_person, lock_person_member_work,
    removal_preview_with_targets, verify_person_member_preview,
};
use super::{SpaceMemberError, parse_role};
use crate::domain::key::KeyKind;
use crate::domain::key::parse_key;
use crate::domain::request_routing::PassingPlan;
use crate::domain::space_state::space_hold_at;
use crate::domain::tenant_space;
use crate::entity::{member, space_goal, space_person};
use crate::messages;
use crate::repository::{GoalRepository, MemberRepository, PersonRepository};
use crate::{
    AgentMembershipEffect, CallTarget, Caller, ConfirmationOperation, LibraryState,
    RemovalConfirmation, SpaceAccessError, SpaceEntry, SpaceReference, Write, WriteOperation,
    lock_tenant_for_write, open_space,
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
pub(crate) struct ResolvedRecipients {
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) goals: BTreeMap<Uuid, Uuid>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) requests: Option<Uuid>,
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
            leave_space_in(write, caller, space, recipients, confirmation.clone()).await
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
    if matches!(confirmation, RemovalConfirmation::Confirmed(_)) {
        lock_person_member_work(
            write,
            (target.tenant_id, target.space_id, target.account_id),
            MemberWorkLock::All,
            &[],
        )
        .await?;
    }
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
    let token = match confirmation {
        RemovalConfirmation::Approved => {
            return apply_leave_member(write, caller, target, resolved).await;
        }
        RemovalConfirmation::Preview => None,
        RemovalConfirmation::Confirmed(token) => Some(token),
    };
    let preview = leave_preview(
        write,
        caller,
        &target,
        (account.name, space_name),
        &resolved,
    )
    .await?;
    verify_person_member_preview(
        MemberPreviewKind::Leave,
        ConfirmationOperation::LeaveSpace,
        &target,
        preview,
        token.as_deref(),
    )?;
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
            passing: PassingPlan::Automatic {
                cause: "member_left",
                preferred: resolved.requests,
            },
            goal_default: None,
            goal_targets: &resolved.goals,
            approval: None,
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
    let eligible = active_eligible_recipients(transaction, caller, target).await?;
    let requests = recipients
        .requests
        .as_deref()
        .map(|person| find_recipient(&eligible, person, "requests"))
        .transpose()?;
    let ownership = if target.account_id.to_string() == caller.person_id() {
        GoalOwnership::SelfOwned
    } else {
        GoalOwnership::RemovedMember
    };
    let goals = resolve_goal_targets(
        transaction,
        target,
        &recipients.goals,
        (&eligible, ownership),
    )
    .await?;
    Ok(ResolvedRecipients { goals, requests })
}

pub(crate) async fn resolve_viewer_goal_targets(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: &member::Model,
    goals: &BTreeMap<String, String>,
) -> Result<BTreeMap<Uuid, Uuid>, SpaceMemberError> {
    if goals.is_empty() {
        return Ok(BTreeMap::new());
    }
    let eligible = active_eligible_recipients(transaction, caller, target).await?;
    resolve_goal_targets(
        transaction,
        target,
        goals,
        (&eligible, GoalOwnership::MadeViewer),
    )
    .await
}

async fn active_eligible_recipients(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    target: &member::Model,
) -> Result<Vec<EligibleRecipient>, SpaceMemberError> {
    let roster = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(&caller.tenant_id, &target.space_id.to_string())
        .await?;
    eligible_recipients(transaction, &caller.tenant_id, &roster, target).await
}

#[derive(Clone, Copy)]
enum GoalOwnership {
    MadeViewer,
    RemovedMember,
    SelfOwned,
}

pub(super) struct EligibleRecipient {
    pub(super) id: Uuid,
    pub(super) username: String,
}

pub(super) async fn eligible_recipients(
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
    let eligible = active_eligible_recipients(transaction, caller, target).await?;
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

pub(super) fn find_recipient(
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
    (eligible, ownership): (&[EligibleRecipient], GoalOwnership),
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
        let goal = find_goal(&goals, goal_ref, ownership)?;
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
    ownership: GoalOwnership,
) -> Result<&'a space_goal::Model, SpaceMemberError> {
    let invalid = || SpaceMemberError::InvalidInput {
        field: "goals",
        code: "invalid",
        detail: match ownership {
            GoalOwnership::RemovedMember => {
                message!(messages, "core-validation-failed-member-removal-goal")
            }
            GoalOwnership::MadeViewer => {
                message!(messages, "core-validation-failed-member-viewer-goal")
            }
            GoalOwnership::SelfOwned => message!(messages, "core-validation-failed-member-goal"),
        },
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

pub(super) fn invalid_recipient(field: &'static str) -> SpaceMemberError {
    SpaceMemberError::InvalidInput {
        field,
        code: "invalid",
        detail: message!(messages, "core-validation-failed-member-recipient"),
    }
}
