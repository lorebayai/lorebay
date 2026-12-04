use sea_orm::{ConnectionTrait, DbErr};

use crate::repository::MemberRepository;
use crate::{Membership, MembershipPage, OperationHandle, SpaceRole};

pub use create_space::create_space_as_owner;
pub use rules::{
    SpaceMember, SpaceMemberError, add_space_member, change_space_member_role, list_space_members,
    read_role, remove_space_member,
};

/// Reads one person's memberships; the caller checks the tenant.
pub async fn read_memberships(
    handle: OperationHandle<'_>,
    request: MembershipPage<'_>,
) -> anyhow::Result<Vec<Membership>> {
    let rows = MemberRepository::builder()
        .connection(handle.transaction())
        .build()
        .memberships(request.person_id, request.after_number, request.limit)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Membership {
                space_id: row.space_id.to_string(),
                space_number: row.space_number,
                role: SpaceRole::try_from(row.role.as_str())?,
            })
        })
        .collect()
}

/// Removes memberships inside the caller's account-removal transaction.
pub async fn delete_memberships_by_accounts<C: ConnectionTrait>(
    connection: &C,
    ids: &[String],
) -> Result<(), DbErr> {
    MemberRepository::builder()
        .connection(connection)
        .build()
        .delete_by_accounts(ids)
        .await
}

mod create_space;
mod rules;
