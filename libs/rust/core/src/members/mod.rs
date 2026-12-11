use crate::domain::stored::{require_stored_id, stored_time};
use crate::repository::{MemberRepository, PersonRepository};
use crate::{
    Membership, MembershipPage, OperationHandle, SpaceRole, TenantError, lock_tenant_for_write,
};
use sea_orm::sea_query::LockType;

pub use create_space::create_space_as_owner;
pub use rules::{
    MemberAddition, SpaceMember, SpaceMemberError, add_space_member, change_space_member_role,
    list_space_members, read_role, remove_space_member,
};

/// Reads one person's memberships in a live tenant.
pub async fn read_memberships(
    handle: OperationHandle<'_>,
    request: MembershipPage<'_>,
) -> anyhow::Result<Vec<Membership>> {
    handle.check_live_tenant(request.tenant_id).await?;
    if PersonRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(request.tenant_id, request.person_id)
        .await
        .map_err(TenantError::from)?
        .is_none()
    {
        return Ok(Vec::new());
    }
    let after = match request.after {
        Some(position) => Some((
            stored_time(position.joined_at)?,
            require_stored_id(position.space_id)?,
        )),
        None => None,
    };
    let rows = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .memberships(request.person_id, after, Some(request.limit))
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Membership {
                space_id: row.space_id.to_string(),
                joined_at: row.created_at.timestamp_millis(),
                role: SpaceRole::try_from(row.role.as_str())?,
            })
        })
        .collect()
}

/// Removes memberships inside the caller's account-removal transaction.
pub async fn delete_memberships_by_accounts(
    write: &mut crate::Write<'_>,
    tenant: &str,
    ids: &[String],
) -> Result<(), TenantError> {
    lock_tenant_for_write(write.transaction(), tenant).await?;
    PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_people(tenant, LockType::NoKeyUpdate)
        .await?;
    let ids = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(tenant, ids)
        .await?
        .into_iter()
        .map(|person| person.id.to_string())
        .collect::<Vec<_>>();
    for id in ids {
        depart_memberships(write, tenant, &id, "person_removed").await?;
    }
    Ok(())
}

mod create_space;
mod rules;

mod departure;
pub(crate) use departure::depart_memberships;
