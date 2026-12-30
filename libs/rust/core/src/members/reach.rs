use std::collections::BTreeMap;

use sea_orm::{IntoActiveModel, Set};
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::rules::{person_member, save_person_member};
use super::{PersonMemberRoles, SpaceMember, SpaceMemberError};
use crate::domain::{stored::stored_time, tenant_space};
use crate::entity::{member, space, space_person};
use crate::operation::object_refs;
use crate::repository::{MemberRepository, PersonRepository};
use crate::{
    CallTarget, Caller, MEMBER_CHANGED, MEMBER_JOINED, SpaceAccessError, SpaceEntry, SpaceRole,
    Write, WriteOperation, lock_tenant_for_write, open_space,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReachJoin {
    pub member: SpaceMember,
    pub joined: bool,
    pub changed: bool,
}

/// Joins or raises a person with reach to Owner, subject to their Space-role cap.
///
/// `write_once` and `LibraryState::run_retrying_write` rerun this on `SpaceAccessError::StalePlan`.
/// In a transaction of your own, roll it back, host writes and idempotency claim included, and
/// retry the original inputs with [`crate::retry_stale_plan`].
pub async fn join_space_as_owner_in(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    confirm: bool,
) -> Result<ReachJoin, SpaceMemberError> {
    caller.person()?;
    write
        .begin_operation(
            caller,
            WriteOperation::JoinSpaceAsOwner,
            CallTarget::Space(space),
        )
        .await??;
    let (person, space, existing) = lock_reach_join(write, caller, space).await?;
    let active = existing.as_ref().filter(|row| row.state == "active");
    if !person.reach {
        return Err(if active.is_some() {
            SpaceAccessError::PermissionRequired
        } else {
            SpaceAccessError::NotFound
        }
        .into());
    }
    let space = open_space(write, space.id, SpaceEntry::Other).await?;
    if let Some(owner) = active.filter(|row| row.own_role == SpaceRole::Owner.as_str()) {
        let through_reach = owner.through_reach;
        write.finish_without_record();
        return Ok(ReachJoin {
            member: person_member(person, SpaceRole::Owner, through_reach),
            joined: false,
            changed: false,
        });
    }
    if !confirm {
        return Err(SpaceMemberError::JoinPreview {
            space_name: space.name,
        });
    }
    let roles = PersonMemberRoles::of_reach_join(&person)?;
    let joined = save_reach_membership(write, existing, &space, person.id, roles).await?;
    write.record_kind_metadata(
        WriteOperation::JoinSpaceAsOwner,
        if joined {
            MEMBER_JOINED
        } else {
            MEMBER_CHANGED
        },
        &caller.tenant_id,
        (
            vec![object_refs("person", person.id, Some(space.id))],
            BTreeMap::from([("reach".to_owned(), Value::Bool(true))]),
        ),
    );
    Ok(ReachJoin {
        member: person_member(person, roles.own(), roles.through_reach()),
        joined,
        changed: true,
    })
}

async fn lock_reach_join(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
) -> Result<(space_person::Model, space::Model, Option<member::Model>), SpaceMemberError> {
    let transaction = write.transaction();
    lock_tenant_for_write(transaction, &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let person = PersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_active_by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let (space, _) = tenant_space(transaction, caller, space).await?;
    write.check_planned_space(space.id)?;
    let members = MemberRepository::builder().connection(transaction).build();
    let space_id = space.id.to_string();
    members.lock_space(&space_id).await?;
    let existing = members
        .any_by_space_and_account(&space_id, caller.person_id())
        .await?;
    Ok((person, space, existing))
}

async fn save_reach_membership(
    write: &Write<'_>,
    existing: Option<member::Model>,
    space: &space::Model,
    person: Uuid,
    roles: PersonMemberRoles,
) -> Result<bool, SpaceMemberError> {
    let transaction = write.transaction();
    match existing {
        Some(active) if active.state == "active" => {
            let mut model = active.into_active_model();
            roles.set_on(&mut model);
            model.updated_at = Set(stored_time(write.now_millis()?)?);
            MemberRepository::builder()
                .connection(transaction)
                .build()
                .update(model)
                .await?;
            Ok(false)
        }
        existing => {
            save_person_member(
                write,
                existing,
                (space.tenant_id, space.id, person),
                roles,
                false,
            )
            .await?;
            Ok(true)
        }
    }
}
