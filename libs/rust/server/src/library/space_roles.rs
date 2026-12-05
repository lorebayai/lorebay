use futures_util::future::BoxFuture;
use lorebay_auth::OrgTenant;
use lorebay_core::{
    Membership, MembershipPage, OperationHandle, SpaceRole, SpaceRoles, read_memberships, read_role,
};

pub(super) struct Roles {
    pub org_tenant: OrgTenant,
}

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
            // TODO(#349): use the namespace resolved from the request address.
            if self.org_tenant.get() != Some(request.tenant_id) {
                return Ok(Vec::new());
            }
            read_memberships(handle, request).await
        })
    }
}
