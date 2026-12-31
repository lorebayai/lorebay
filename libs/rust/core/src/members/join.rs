use std::collections::BTreeMap;

use sea_orm::{DatabaseTransaction, DbErr};
use serde_json::json;
use uuid::Uuid;

use super::person_roles::returning_role;
use super::rules::{person_member, save_person_member};
use super::{PersonMemberRoles, SpaceMember, SpaceMemberError, parse_role};
use crate::domain::{
    check_active_person, require_active_person, stored_joining_role, stored_visibility,
    tenant_space,
};
use crate::entity::{member, space, space_person};
use crate::operation::object_refs;
use crate::repository::{MemberRepository, PersonRepository};
use crate::{
    CallContext, CallOperation, CallTarget, Caller, LibraryState, MEMBER_JOINED, OperationHandle,
    SpaceAccessError, SpaceEntry, SpaceVisibility, TenantKind, Write, WriteOperation,
    lock_tenant_for_write, open_space, require_live_tenant,
};

/// Resolves an ordinary person join before the transport looks up a saved outcome.
pub async fn resolve_person_join_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<Uuid, SpaceMemberError> {
    caller.person()?;
    state
        .run_server_read(async |handle| {
            checked_person_join_target(state, handle, caller, space).await
        })
        .await
}

pub(crate) fn may_join_open(
    space: &space::Model,
    membership: Option<&member::Model>,
) -> Result<bool, SpaceAccessError> {
    Ok(
        stored_visibility(space.visibility.as_deref())? == Some(SpaceVisibility::Open)
            && !membership.is_some_and(|row| row.removed_cause.as_deref() == Some("lead_removed")),
    )
}

pub(crate) async fn sponsor_may_join_open(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space: &space::Model,
    membership: Option<&member::Model>,
) -> Result<bool, SpaceAccessError> {
    if caller.tenant_kind != TenantKind::Org || !may_join_open(space, membership)? {
        return Ok(false);
    }
    require_live_tenant(transaction, &caller.tenant_id).await?;
    require_active_person(transaction, caller).await?;
    Ok(true)
}

pub(crate) async fn person_join_target(
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<Uuid, SpaceAccessError> {
    check_active_person(handle, caller).await?;
    let (space, _) = join_target(handle, caller, reference).await?;
    Ok(space.id)
}

/// Joins an eligible Open space at its current joining role.
pub async fn join_space_in(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
) -> Result<SpaceMember, SpaceMemberError> {
    caller.person()?;
    let id = checked_person_join_target(write.state(), write.handle(), caller, space).await?;
    join_prepared_in(write, caller, space, id).await
}

/// Joins a space pinned by a transport to its canonical ID before claiming a key.
/// On `SpaceAccessError::StalePlan`, roll back and find the space again: `reference` no longer
/// names `id`, so running the same write again can't help.
pub async fn join_space_at_in(
    write: &mut Write<'_>,
    caller: &Caller,
    reference: &str,
    id: Uuid,
) -> Result<SpaceMember, SpaceMemberError> {
    caller.person()?;
    let observed =
        checked_person_join_target(write.state(), write.handle(), caller, reference).await?;
    check_join_id(observed, id)?;
    // By ID, so a slug that moves during the write still joins the space found.
    join_prepared_in(write, caller, &id.to_string(), id).await
}

async fn join_target(
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<(space::Model, Option<member::Model>), SpaceAccessError> {
    if reference.contains('\0') {
        return Err(SpaceAccessError::NotFound);
    }
    let tx = handle.transaction();
    let (space, _) = tenant_space(tx, caller, reference).await?;
    let existing = MemberRepository::builder()
        .connection(tx)
        .build()
        .any_by_space_and_account(&space.id.to_string(), caller.person_id())
        .await?;
    if existing.as_ref().is_some_and(|row| row.state == "active")
        || (caller.tenant_kind == TenantKind::Org && may_join_open(&space, existing.as_ref())?)
    {
        Ok((space, existing))
    } else {
        Err(SpaceAccessError::NotFound)
    }
}

async fn join_prepared_in(
    write: &mut Write<'_>,
    caller: &Caller,
    reference: &str,
    id: Uuid,
) -> Result<SpaceMember, SpaceMemberError> {
    let key = id.to_string();
    write
        .begin_operation(caller, WriteOperation::JoinSpace, CallTarget::Space(&key))
        .await??;
    let tx = write.transaction();
    lock_tenant_for_write(tx, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .lock_active_by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_space(&key)
        .await?;
    let (space, existing) = join_target(write.handle(), caller, reference).await?;
    write.check_planned_space(space.id)?;
    let former = existing.as_ref().is_some_and(|row| row.state != "active");
    let space = open_space(write, id, SpaceEntry::Other)
        .await
        .map_err(|error| match error {
            SpaceAccessError::Archived { .. } if former => SpaceAccessError::unnamed_archive(),
            other => other,
        })?;
    if let Some(row) = existing.as_ref().filter(|row| row.state == "active") {
        write.finish_without_record();
        return Ok(person_member(
            person,
            parse_role(&row.own_role)?,
            row.through_reach,
        ));
    }
    let roles = save_joining_person(write, &space, &person, existing).await?;
    write.record_kind_metadata(
        WriteOperation::JoinSpace,
        MEMBER_JOINED,
        &caller.tenant_id,
        (
            vec![object_refs("person", person.id, Some(id))],
            BTreeMap::from([("member_state".to_owned(), json!("active"))]),
        ),
    );
    Ok(person_member(person, roles.own(), false))
}

pub(crate) async fn save_joining_person(
    write: &Write<'_>,
    space: &space::Model,
    person: &space_person::Model,
    existing: Option<member::Model>,
) -> Result<PersonMemberRoles, DbErr> {
    let role = returning_role(stored_joining_role(&space.joining_role)?, existing.as_ref())?;
    let roles = PersonMemberRoles::of(person, role)?;
    save_person_member(
        write,
        existing,
        (space.tenant_id, space.id, person.id),
        roles,
        false,
    )
    .await?;
    Ok(roles)
}

async fn checked_person_join_target(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    reference: &str,
) -> Result<Uuid, SpaceMemberError> {
    let call = CallContext::builder()
        .caller(caller)
        .operation(CallOperation::Write(WriteOperation::JoinSpace))
        .target(CallTarget::Space(reference))
        .build();
    state.allow_call(handle.transaction(), &call).await??;
    Ok(person_join_target(handle, caller, reference).await?)
}

fn check_join_id(observed: Uuid, pinned: Uuid) -> Result<(), SpaceAccessError> {
    if observed == pinned {
        Ok(())
    } else {
        Err(SpaceAccessError::StalePlan)
    }
}
