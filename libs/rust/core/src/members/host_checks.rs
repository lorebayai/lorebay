use std::collections::HashMap;

use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::{check_space_member_add_role, parse_role};
use crate::domain::space_state::space_hold_at;
use crate::domain::stored_adders;
use crate::repository::{MemberRepository, PersonRepository, SpaceRepository};
use crate::{
    LibraryState, SpaceAccessError, SpaceRole, TenantError, lock_tenant_for_person_change,
};

/// Checks a person's right to add someone at `role`, with the tenant and membership locked through
/// commit. Call in a write transaction before child locks. The Host authorizes disclosure and
/// checks caller policy and entitlements. Use a membership write operation to change the row, since
/// upgrading its shared lock can deadlock.
/// Missing or hidden records return `NotFound`. A joinable Open space or a space visible through
/// Reach returns `PermissionRequired` to a nonmember. Grant permission is checked before archive
/// and hold state. Personal spaces refuse invitations. Lock failures return `Database`.
pub async fn check_may_add_to_space(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    tenant: Uuid,
    (person, space): (Uuid, Uuid),
    role: SpaceRole,
) -> Result<(), SpaceAccessError> {
    let tenant_id = tenant.to_string();
    let person = person.to_string();
    // Setup link issuance also takes this tenant lock, before any member lock.
    let locked_tenant = lock_tenant_for_person_change(tx, &tenant_id)
        .await
        .map_err(|error| match error {
            TenantError::Database(error) => SpaceAccessError::Database(error),
            TenantError::NotFound => SpaceAccessError::NotFound,
            error => error.into(),
        })?;
    let active_person = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&tenant_id, &person)
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(SpaceAccessError::NotFound)?;
    let spaces = SpaceRepository::builder().connection(tx).build();
    let space = spaces
        .live_by_id(&space.to_string())
        .await?
        .filter(|space| space.tenant_id == tenant)
        .ok_or(SpaceAccessError::NotFound)?;
    let Some(held) = MemberRepository::builder()
        .connection(tx)
        .build()
        .share_person(space.id, &person)
        .await?
    else {
        let visible = (space.visibility.is_some() && active_person.reach)
            || spaces
                .joinable_by_id(tenant, space.id, active_person.id)
                .await?;
        return Err(if visible {
            SpaceAccessError::PermissionRequired
        } else {
            SpaceAccessError::NotFound
        });
    };
    check_space_member_add_role(parse_role(&held.role)?, stored_adders(&space.adders)?, role)?;
    if space.state == "archived" {
        return Err(SpaceAccessError::Archived { space: space.name });
    }
    if let Some(hold) = space_hold_at(tx, &space).await? {
        return Err(hold.refusal(&state.settings().catalogs));
    }
    // Core gives only organization spaces a visibility setting.
    if space.visibility.is_none() {
        return Err(TenantError::PersonalNamespace {
            name: locked_tenant.name,
        }
        .into());
    }
    Ok(())
}

/// Reads active roles in the requested spaces of this live tenant, including archived spaces.
/// A missing or erased tenant returns `Tenant(NotFound)` unless the input is empty.
pub async fn read_roles_in_spaces(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    person: Uuid,
    spaces: &[Uuid],
) -> Result<HashMap<Uuid, SpaceRole>, SpaceAccessError> {
    if spaces.is_empty() {
        return Ok(HashMap::new());
    }
    let mut spaces = spaces.to_vec();
    spaces.sort_unstable();
    spaces.dedup();
    MemberRepository::builder()
        .connection(tx)
        .build()
        .active_roles_in_spaces(tenant, person, spaces)
        .await?
        .ok_or(TenantError::NotFound)?
        .into_iter()
        .map(|(space, role)| Ok((space, parse_role(&role)?)))
        .collect()
}
