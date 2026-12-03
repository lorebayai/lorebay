use futures_util::future::BoxFuture;
use lorebay_core::members::{read_memberships, read_role};
use lorebay_core::{Membership, MembershipPage, OperationHandle, SpaceRole, SpaceRoles};

const TENANT_ID: &str = "lorebay";

pub(super) struct Roles;

impl SpaceRoles for Roles {
    fn role<'a>(
        &'a self,
        handle: OperationHandle<'a>,
        person_id: &'a str,
        space_id: &'a str,
    ) -> BoxFuture<'a, anyhow::Result<Option<SpaceRole>>> {
        Box::pin(async move { Ok(read_role(handle.transaction(), person_id, space_id).await?) })
    }

    fn memberships<'a>(
        &'a self,
        handle: OperationHandle<'a>,
        request: MembershipPage<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Vec<Membership>>> {
        Box::pin(async move {
            if request.tenant_id != TENANT_ID {
                return Ok(Vec::new());
            }
            read_memberships(handle, request).await
        })
    }
}
